#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod account;
mod device;
mod install;
mod ipa;
mod options;
mod release;
mod ui;

use std::path::PathBuf;

use rootcause::prelude::*;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;

use ui::Ui;

/// What the interface shows: the short reason, then the full report to copy.
#[derive(serde::Serialize)]
struct Failure {
    reason: String,
    details: String,
}

impl From<Report> for Failure {
    fn from(report: Report) -> Self {
        Failure {
            reason: report.format_current_context().to_string(),
            details: report.to_string(),
        }
    }
}

/// Gets the latest IPA from the GitHub repository.
#[tauri::command]
async fn download_ipa(app: AppHandle) -> Result<ipa::Summary, Failure> {
    let dir = std::env::temp_dir().join("ianvil-installer");
    let path = release::download(release::IPA_URL, &dir, |percent| {
        let _ = app.emit("download", percent);
    })
    .await?;
    Ok(ipa::summary(&path)?)
}

#[tauri::command]
fn find_ipa() -> Option<ipa::Summary> {
    ipa::summary(&ipa::beside_program()?).ok()
}

#[tauri::command]
async fn open_ipa(path: PathBuf) -> Result<ipa::Summary, Failure> {
    Ok(ipa::summary(&path)?)
}

#[tauri::command]
async fn pick_ipa(app: AppHandle) -> Result<Option<ipa::Summary>, Failure> {
    let file = app
        .dialog()
        .file()
        .add_filter("Application iOS", &["ipa"])
        .blocking_pick_file();
    let Some(path) = file.and_then(|f| f.into_path().ok()) else {
        return Ok(None);
    };
    Ok(Some(ipa::summary(&path)?))
}

#[tauri::command]
async fn devices() -> Result<Vec<device::Info>, Failure> {
    Ok(device::list().await?)
}

#[tauri::command]
async fn install(
    ui: State<'_, Ui>,
    ipa: PathBuf,
    udid: String,
    options: options::Options,
    credentials: Option<account::Credentials>,
    signed_in: State<'_, account::SignedIn>,
) -> Result<install::Outcome, Failure> {
    Ok(install::run(&ui, &ipa, &udid, &options, credentials, &signed_in).await?)
}

/// Puts a new pairing file in the Ianvil already on the device.
#[tauri::command]
async fn pair(udid: String) -> Result<(), Failure> {
    let device = device::open(&udid).await?;
    let ianvil = device.installed_ianvil().await?;
    Ok(device.place_pairing_file(&ianvil).await?)
}

/// From then on the iPhone also shows up without its cable.
#[tauri::command]
async fn enable_wifi(udid: String) -> Result<(), Failure> {
    Ok(device::open(&udid).await?.enable_wifi().await?)
}

/// Returns false when the user closes the save dialog.
#[tauri::command]
async fn export_pairing(app: AppHandle, udid: String) -> Result<bool, Failure> {
    let bytes = device::open(&udid).await?.pairing_file().await?;
    let file = app
        .dialog()
        .file()
        .set_file_name("ALTPairingFile.mobiledevicepairing")
        .blocking_save_file();
    let Some(path) = file.and_then(|f| f.into_path().ok()) else {
        return Ok(false);
    };
    std::fs::write(path, bytes)
        .context("Impossible d'enregistrer le fichier")
        .map_err(|e| Failure::from(e.into_dynamic()))?;
    Ok(true)
}

/// The user's reply to the question sent by `Ui::ask`; `None` cancels.
#[tauri::command]
fn answer(ui: State<'_, Ui>, value: Option<String>) {
    ui.answer(value);
}

fn main() {
    #[allow(deprecated)] // isideload builds rustls with ring only.
    rustls::crypto::ring::default_provider()
        .install_default()
        .expect("rustls is set up once");
    isideload::init().expect("error hooks are set up once");

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            use tauri::Manager;
            app.manage(Ui::new(app.handle().clone()));
            app.manage(account::SignedIn::default());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            download_ipa,
            find_ipa,
            open_ipa,
            pick_ipa,
            devices,
            install,
            pair,
            export_pairing,
            enable_wifi,
            answer
        ])
        .run(tauri::generate_context!())
        .expect("the window could not be opened");
}
