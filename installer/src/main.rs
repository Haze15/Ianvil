mod account;
mod device;
mod ipa;
mod prompt;

use std::{io::Write, path::PathBuf};

use isideload::{
    dev::devices::DevicesApi,
    sideload::{
        SideloaderBuilder, TeamSelection, builder::MaxCertsBehavior,
        cert_identity::CertificateIdentity, install::install_app,
    },
    util::{
        callbacks::{ExtensionsBehaviorCallbackBox, MaxCertsCallbackBox},
        keyring_storage::KeyringStorage,
    },
};
use rootcause::prelude::*;

const MACHINE_NAME: &str = "Ianvil Installer";

/// OS credential store: holds the signing key and the anisette state, never the password.
fn storage() -> KeyringStorage {
    KeyringStorage::new("ianvil-installer".into())
}

fn max_certs_behavior() -> MaxCertsBehavior<MaxCertsCallbackBox> {
    MaxCertsBehavior::Prompt(Box::new(|certs| Box::pin(account::choose_certs(certs))))
}

#[tokio::main]
async fn main() {
    let result = run().await;
    if let Err(e) = &result {
        eprintln!("\nÉchec :\n{e}");
    }
    // Opened by double-click, the console closes as soon as the program ends.
    if cfg!(windows) {
        let _ = prompt::line("\nEntrée pour fermer.");
    }
    if result.is_err() {
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Report> {
    #[allow(deprecated)] // isideload builds rustls with ring only.
    rustls::crypto::ring::default_provider()
        .install_default()
        .map_err(|_| report!("rustls déjà initialisé"))?;
    isideload::init()?;

    println!("Installeur Ianvil\n");
    let ipa_path = ipa::locate(std::env::args_os().nth(1).map(PathBuf::from))?;
    // Unpack first: a bad file must fail before the Apple ID is asked for.
    let app = ipa::unpack(&ipa_path)?;
    println!("IPA     {} ({})", ipa_path.display(), app.bundle_id()?);

    let device = device::select().await?;
    println!("iPhone  {} (iOS {})\n", device.name, device.version);

    let (email, session) = account::login().await?;

    let mut sideloader =
        SideloaderBuilder::<MaxCertsCallbackBox, ExtensionsBehaviorCallbackBox>::new(
            session,
            email.clone(),
        )
        .team_selection(TeamSelection::PromptOnce(account::choose_team))
        .max_certs_behavior(max_certs_behavior())
        .storage(Box::new(storage()))
        .machine_name(MACHINE_NAME.into())
        .build();

    println!("Certificat…");
    let team = sideloader.get_team().await?;
    let cert = CertificateIdentity::retrieve(
        MACHINE_NAME,
        &email,
        sideloader.get_dev_session(),
        &team,
        &storage(),
        &max_certs_behavior(),
    )
    .await?;
    // isideload only embeds the certificate for SideStore's own bundle ID. Without it Ianvil
    // could not re-sign apps, and would revoke this certificate to get one of its own.
    app.embed_certificate(
        &cert.get_serial_number(),
        &cert.as_p12(&cert.machine_id).await?,
    )?;

    println!("Signature…");
    sideloader
        .get_dev_session()
        .ensure_device_registered(&team, &device.name, &device.udid, None)
        .await?;
    let installed_id = format!("{}.{}", app.bundle_id()?, team.team_id);
    let (signed, _) = sideloader
        .sign_app(
            app.path.clone(),
            Some(team),
            false,
            None::<fn(f32) -> std::future::Ready<()>>,
            None,
            None,
        )
        .await?;

    println!("Installation, garde l'iPhone branché et déverrouillé…");
    install_app(&device.provider, &signed, |percent| {
        print!("\r  {percent} %");
        let _ = std::io::stdout().flush();
    })
    .await?;
    println!();

    println!("Pairing…");
    if let Err(e) = device.place_pairing_file(&installed_id).await {
        eprintln!(
            "Ianvil est installé, mais sans fichier de pairing :\n{e}\nRelance l'installeur, ou importe-le depuis Ianvil."
        );
    }

    println!(
        "\nIanvil est installé. Sur l'iPhone :\n\
         1. Réglages > Confidentialité et sécurité > Mode développeur : active, puis redémarre.\n\
         2. Réglages > Général > VPN et gestion de l'appareil : fais confiance à {email}.\n\
         3. Installe LocalDevVPN depuis l'App Store et active-le.\n\
         4. Ouvre Ianvil et connecte le même Apple ID."
    );
    Ok(())
}
