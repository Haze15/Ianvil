use isideload::{
    anisette::remote_v3::RemoteV3AnisetteProvider,
    auth::apple_account::{AppleAccount, TwoFactorCallbackParams, TwoFactorCallbackResponse},
    dev::{
        certificates::DevelopmentCertificate,
        developer_session::DeveloperSession,
        teams::{DeveloperTeam, TeamsApi},
    },
};
use rootcause::prelude::*;

use crate::{
    install::storage,
    ui::{Choice, Question, Ui},
};

pub async fn login(ui: &Ui, email: &str, password: &str) -> Result<DeveloperSession, Report> {
    let asker = ui.clone();
    let mut account = AppleAccount::builder(email)
        .anisette_provider(
            RemoteV3AnisetteProvider::default_provider()?.set_storage(Box::new(storage())),
        )
        .login(password, move |params| {
            let ui = asker.clone();
            async move { two_factor(&ui, params).await }
        })
        .await
        .context("Apple a refusé la connexion")?;
    DeveloperSession::from_account(&mut account).await
}

async fn two_factor(
    ui: &Ui,
    params: TwoFactorCallbackParams,
) -> Result<TwoFactorCallbackResponse, Report> {
    let choice = |value: String, label: String| Choice {
        value,
        label,
        detail: String::new(),
    };
    let mut choices = vec![choice("d".into(), "Envoyer sur mes appareils Apple".into())];
    choices.extend(params.numbers.iter().map(|n| {
        let label = format!("SMS au {}", n.number_with_dial_code);
        choice(format!("p{}", n.id), label)
    }));
    if !params.unknown {
        choices.push(choice("r".into(), "Renvoyer le code".into()));
    }
    let question = Question::Code {
        error: params.last_error,
        sent: !params.unknown,
        choices,
    };
    match ui.ask(question).await? {
        None => Ok(TwoFactorCallbackResponse::Abort),
        Some(answer) => parse_two_factor(&answer).ok_or_else(|| report!("Code invalide")),
    }
}

fn parse_two_factor(answer: &str) -> Option<TwoFactorCallbackResponse> {
    match answer {
        "d" => Some(TwoFactorCallbackResponse::SendToDevices),
        "r" => Some(TwoFactorCallbackResponse::ResendCode),
        code if code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()) => {
            Some(TwoFactorCallbackResponse::SubmitCode(code.into()))
        }
        other => Some(TwoFactorCallbackResponse::SendSms(
            other.strip_prefix('p')?.parse().ok()?,
        )),
    }
}

pub async fn team(ui: &Ui, session: &mut DeveloperSession) -> Result<DeveloperTeam, Report> {
    let mut teams = session.list_teams().await?;
    if teams.is_empty() {
        bail!("Cet Apple ID n'a pas d'équipe de développement");
    }
    if teams.len() == 1 {
        return Ok(teams.remove(0));
    }
    let choices = teams
        .iter()
        .map(|t| Choice {
            value: t.team_id.clone(),
            label: t.name.clone().unwrap_or_else(|| "Sans nom".into()),
            detail: t.team_id.clone(),
        })
        .collect();
    let id = ui
        .ask(Question::Team { choices })
        .await?
        .ok_or_else(|| report!("Installation annulée"))?;
    teams
        .into_iter()
        .find(|t| t.team_id == id)
        .ok_or_else(|| report!("Équipe inconnue"))
}

/// Apple limits free accounts to very few certificates: one must go before a new one is issued.
pub async fn revoke(
    ui: &Ui,
    certs: Vec<DevelopmentCertificate>,
) -> Result<Option<Vec<String>>, Report> {
    let choices = certs
        .into_iter()
        .filter_map(|c| {
            Some(Choice {
                value: c.serial_number?,
                label: c.machine_name.unwrap_or_else(|| "Machine inconnue".into()),
                detail: c.name.unwrap_or_default(),
            })
        })
        .collect();
    let serial = ui.ask(Question::Revoke { choices }).await?;
    Ok(serial.map(|s| vec![s]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_factor_answers() {
        use TwoFactorCallbackResponse::*;
        assert!(matches!(parse_two_factor("012345"), Some(SubmitCode(c)) if c == "012345"));
        assert!(matches!(parse_two_factor("p3"), Some(SendSms(3))));
        assert!(matches!(parse_two_factor("d"), Some(SendToDevices)));
        assert!(matches!(parse_two_factor("r"), Some(ResendCode)));
        for bad in ["", "p", "px", "12345", "é"] {
            assert!(parse_two_factor(bad).is_none(), "{bad}");
        }
    }
}
