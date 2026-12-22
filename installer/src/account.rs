use isideload::{
    anisette::remote_v3::RemoteV3AnisetteProvider,
    auth::apple_account::{AppleAccount, TwoFactorCallbackParams, TwoFactorCallbackResponse},
    dev::{
        certificates::DevelopmentCertificate, developer_session::DeveloperSession,
        teams::DeveloperTeam,
    },
};
use rootcause::prelude::*;

use crate::{prompt, storage};

pub async fn login() -> Result<(String, DeveloperSession), Report> {
    let email = prompt::line("Apple ID (email) :")?;
    let password = rpassword::prompt_password("Mot de passe (invisible, jamais enregistré) : ")?;

    println!("Connexion à Apple…");
    let mut account = AppleAccount::builder(&email)
        .anisette_provider(
            RemoteV3AnisetteProvider::default_provider()?.set_storage(Box::new(storage())),
        )
        .login(&password, two_factor)
        .await
        .context("Connexion refusée")?;
    let session = DeveloperSession::from_account(&mut account).await?;
    Ok((email, session))
}

async fn two_factor(params: TwoFactorCallbackParams) -> Result<TwoFactorCallbackResponse, Report> {
    if let Some(error) = &params.last_error {
        println!("Apple : {error}");
    }
    println!("\nValidation en deux étapes. Tape le code reçu, ou :");
    println!("  d    recevoir le code sur tes appareils Apple");
    if !params.unknown {
        println!("  r    renvoyer le code");
    }
    for n in &params.numbers {
        println!(
            "  p{}   recevoir un SMS au {}",
            n.id, n.number_with_dial_code
        );
    }
    loop {
        if let Some(response) = parse_two_factor(&prompt::line(">")?, params.unknown) {
            return Ok(response);
        }
        println!("Réponse non reconnue : 6 chiffres, ou un des choix ci-dessus.");
    }
}

fn parse_two_factor(answer: &str, unknown: bool) -> Option<TwoFactorCallbackResponse> {
    match answer {
        "d" => Some(TwoFactorCallbackResponse::SendToDevices),
        "r" if !unknown => Some(TwoFactorCallbackResponse::ResendCode),
        code if code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()) => {
            Some(TwoFactorCallbackResponse::SubmitCode(code.into()))
        }
        other => Some(TwoFactorCallbackResponse::SendSms(
            other.strip_prefix('p')?.parse().ok()?,
        )),
    }
}

#[allow(clippy::ptr_arg)] // Signature required by TeamSelection.
pub fn choose_team(teams: &Vec<DeveloperTeam>) -> Option<String> {
    println!("Plusieurs équipes de développement :");
    for (i, team) in teams.iter().enumerate() {
        let name = team.name.as_deref().unwrap_or("sans nom");
        println!("  {}  {} ({})", i + 1, name, team.team_id);
    }
    let i = prompt::index("Laquelle ?", teams.len()).ok()?;
    Some(teams[i].team_id.clone())
}

/// Apple limits free accounts to very few certificates: one must go before a new one is issued.
pub async fn choose_certs(
    certs: Vec<DevelopmentCertificate>,
) -> Result<Option<Vec<String>>, Report> {
    println!("\nLimite de certificats atteinte. Certificats actuels :");
    for (i, cert) in certs.iter().enumerate() {
        println!(
            "  {}  {} ({})",
            i + 1,
            cert.name.as_deref().unwrap_or("sans nom"),
            cert.machine_name.as_deref().unwrap_or("machine inconnue"),
        );
    }
    println!("Attention : les apps signées avec le certificat révoqué ne s'ouvriront plus.");
    loop {
        let answer = prompt::line("Numéro à révoquer (vide = annuler) :")?;
        if answer.is_empty() {
            return Ok(None);
        }
        let Some(i) = prompt::parse_index(&answer, certs.len()) else {
            println!("Tape un nombre entre 1 et {}.", certs.len());
            continue;
        };
        let serial = certs[i].serial_number.clone();
        return Ok(Some(vec![
            serial.ok_or_else(|| report!("Certificat sans numéro de série"))?,
        ]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_factor_answers() {
        use TwoFactorCallbackResponse::*;
        assert!(matches!(parse_two_factor("012345", false), Some(SubmitCode(c)) if c == "012345"));
        assert!(matches!(parse_two_factor("p3", false), Some(SendSms(3))));
        assert!(matches!(parse_two_factor("d", true), Some(SendToDevices)));
        assert!(matches!(parse_two_factor("r", false), Some(ResendCode)));
        for bad in ["", "p", "px", "12345", "é"] {
            assert!(parse_two_factor(bad, false).is_none(), "{bad}");
        }
        assert!(parse_two_factor("r", true).is_none());
    }
}
