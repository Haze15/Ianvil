use std::{
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

use isideload::{
    dev::devices::DevicesApi,
    sideload::{
        SideloaderBuilder, builder::MaxCertsBehavior, cert_identity::CertificateIdentity,
        install::install_app,
    },
    util::{
        callbacks::{ExtensionsBehaviorCallbackBox, MaxCertsCallbackBox},
        keyring_storage::KeyringStorage,
    },
};
use rootcause::prelude::*;

use crate::{
    account, device, ipa,
    ui::{Step, Ui},
};

const MACHINE_NAME: &str = "Ianvil Installer";

/// OS credential store: holds the signing key and the anisette state, never the password.
pub fn storage() -> KeyringStorage {
    KeyringStorage::new("ianvil-installer".into())
}

#[derive(serde::Serialize)]
pub struct Outcome {
    /// Set when Ianvil is installed but its pairing file could not be placed.
    pairing_error: Option<String>,
}

pub async fn run(
    ui: &Ui,
    ipa: &Path,
    udid: &str,
    email: &str,
    password: &str,
) -> Result<Outcome, Report> {
    // Local checks first: they must fail before the Apple ID is used.
    let app = ipa::unpack(ipa)?;
    let device = device::open(udid).await?;

    ui.step(Step::Login, 0);
    let mut session = account::login(ui, email, password).await?;
    let team = account::team(ui, &mut session).await?;

    ui.step(Step::Certificate, 0);
    let asker = ui.clone();
    let on_limit: MaxCertsCallbackBox = Box::new(move |certs| {
        let ui = asker.clone();
        Box::pin(async move { account::revoke(&ui, certs).await })
    });
    let cert = CertificateIdentity::retrieve(
        MACHINE_NAME,
        email,
        &mut session,
        &team,
        &storage(),
        &MaxCertsBehavior::Prompt(on_limit),
    )
    .await?;
    // isideload only embeds the certificate for SideStore's own bundle ID. Without it Ianvil
    // could not re-sign apps, and would revoke this certificate to get one of its own.
    app.embed_certificate(
        &cert.get_serial_number(),
        &cert.as_p12(&cert.machine_id).await?,
    )?;

    ui.step(Step::Sign, 0);
    session
        .ensure_device_registered(&team, &device.info.name, udid, None)
        .await?;
    let installed_id = format!("{}.{}", app.summary()?.bundle_id, team.team_id);
    // The certificate exists by now, so its limit cannot be reached again: the default is enough.
    let mut sideloader =
        SideloaderBuilder::<MaxCertsCallbackBox, ExtensionsBehaviorCallbackBox>::new(
            session,
            email.into(),
        )
        .storage(Box::new(storage()))
        .machine_name(MACHINE_NAME.into())
        .build();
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

    ui.step(Step::Install, 0);
    // The code from Apple can take minutes: the connection may have changed, above all in Wi-Fi.
    let device = device::open(udid).await?;
    let shown = AtomicU64::new(0);
    install_app(&device.provider, &signed, |percent| {
        // Called for every chunk: only tell the window when the number changes.
        if shown.swap(percent, Ordering::Relaxed) != percent {
            ui.step(Step::Install, percent);
        }
    })
    .await?;

    ui.step(Step::Pairing, 0);
    let pairing = device.place_pairing_file(&installed_id).await;
    ui.step(Step::Pairing, 100);
    Ok(Outcome {
        pairing_error: pairing.err().map(|e| e.to_string()),
    })
}
