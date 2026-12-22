use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

use plist::{Dictionary, Value};
use rootcause::prelude::*;
use tempfile::TempDir;
use zip::ZipArchive;

use crate::prompt;

const FILE_NAME: &str = "Ianvil.ipa";

/// An unpacked `.app`, deleted when dropped.
pub struct App {
    pub path: PathBuf,
    _dir: TempDir,
}

/// The command line argument, else `Ianvil.ipa` beside the program or in the current folder.
pub fn locate(arg: Option<PathBuf>) -> Result<PathBuf, Report> {
    if let Some(path) = arg {
        return Ok(path);
    }
    let beside_exe = std::env::current_exe()
        .ok()
        .map(|p| p.with_file_name(FILE_NAME));
    for path in beside_exe.into_iter().chain([PathBuf::from(FILE_NAME)]) {
        if path.is_file() {
            return Ok(path);
        }
    }
    let answer = prompt::line("Glisse Ianvil.ipa ici puis Entrée :")?;
    // Terminals quote dropped paths that contain spaces.
    Ok(PathBuf::from(answer.trim_matches(['"', '\''])))
}

pub fn unpack(ipa: &Path) -> Result<App, Report> {
    let file = File::open(ipa).context(format!("Impossible d'ouvrir {}", ipa.display()))?;
    let dir = tempfile::tempdir()?;
    ZipArchive::new(file)
        .context("Ce fichier n'est pas un IPA valide")?
        .extract(dir.path())?;
    let payload = dir.path().join("Payload");
    if !payload.is_dir() {
        bail!(
            "Pas de dossier Payload. Si c'est le .zip de GitHub, dézippe-le et prends Ianvil.ipa."
        );
    }
    let path = fs::read_dir(payload)?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .ok_or_else(|| report!("Pas d'application dans cet IPA"))?;
    Ok(App { path, _dir: dir })
}

impl App {
    fn info(&self) -> Result<Dictionary, Report> {
        Ok(plist::from_file(self.path.join("Info.plist")).context("Info.plist illisible")?)
    }

    pub fn bundle_id(&self) -> Result<String, Report> {
        let info = self.info()?;
        let id = info.get("CFBundleIdentifier").and_then(Value::as_string);
        Ok(id
            .ok_or_else(|| report!("Identifiant d'app manquant"))?
            .to_string())
    }

    /// Where Ianvil looks for its own certificate: `Bundle+AltStore.swift`.
    pub fn embed_certificate(&self, serial: &str, p12: &[u8]) -> Result<(), Report> {
        let mut info = self.info()?;
        info.insert("ALTCertificateID".into(), serial.into());
        plist::to_file_binary(self.path.join("Info.plist"), &info)?;
        fs::write(self.path.join("ALTCertificate.p12"), p12)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn archive(dir: &Path, entry: &str) -> PathBuf {
        let path = dir.join("test.ipa");
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        zip.start_file(entry, SimpleFileOptions::default()).unwrap();
        zip.write_all(br#"<plist version="1.0"><dict><key>CFBundleIdentifier</key><string>com.Ianvil.Ianvil</string></dict></plist>"#).unwrap();
        zip.finish().unwrap();
        path
    }

    #[test]
    fn embeds_the_certificate() {
        let dir = tempfile::tempdir().unwrap();
        let app = unpack(&archive(dir.path(), "Payload/SideStore.app/Info.plist")).unwrap();
        app.embed_certificate("ABC", b"p12").unwrap();
        assert_eq!(app.bundle_id().unwrap(), "com.Ianvil.Ianvil");
        let info = app.info().unwrap();
        assert_eq!(
            info.get("ALTCertificateID").unwrap().as_string(),
            Some("ABC")
        );
        assert_eq!(
            fs::read(app.path.join("ALTCertificate.p12")).unwrap(),
            b"p12"
        );
    }

    #[test]
    fn rejects_other_archives() {
        let dir = tempfile::tempdir().unwrap();
        assert!(unpack(&archive(dir.path(), "Ianvil.ipa")).is_err());
        assert!(unpack(&dir.path().join("absent.ipa")).is_err());
    }
}
