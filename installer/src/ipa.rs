use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

use plist::{Dictionary, Value};
use rootcause::prelude::*;
use tempfile::TempDir;
use zip::ZipArchive;

const FILE_NAME: &str = "Ianvil.ipa";

/// An unpacked `.app`, deleted when dropped.
pub struct App {
    pub path: PathBuf,
    _dir: TempDir,
}

#[derive(serde::Serialize)]
pub struct Summary {
    path: PathBuf,
    name: String,
    version: String,
    pub bundle_id: String,
}

pub fn beside_program() -> Option<PathBuf> {
    let path = std::env::current_exe().ok()?.with_file_name(FILE_NAME);
    path.is_file().then_some(path)
}

/// Reads an IPA without unpacking it.
pub fn summary(ipa: &Path) -> Result<Summary, Report> {
    let mut archive = open(ipa)?;
    let entry = archive
        .file_names()
        .filter_map(Result::ok)
        .find(|n| n.starts_with("Payload/") && n.ends_with(".app/Info.plist") && n.matches('/').count() == 2)
        .map(|n| n.to_string())
        .ok_or_else(|| report!("Pas d'application dans ce fichier. Si c'est le .zip de GitHub, dézippe-le et prends Ianvil.ipa."))?;
    let mut bytes = Vec::new();
    archive.by_name(&entry)?.read_to_end(&mut bytes)?;
    let info = plist::from_bytes(&bytes).context("Info.plist illisible")?;
    describe(ipa, &info)
}

fn describe(path: &Path, info: &Dictionary) -> Result<Summary, Report> {
    let text = |key: &str| info.get(key).and_then(Value::as_string).map(str::to_string);
    Ok(Summary {
        path: path.into(),
        name: text("CFBundleDisplayName")
            .or_else(|| text("CFBundleName"))
            .unwrap_or_default(),
        version: text("CFBundleShortVersionString").unwrap_or_default(),
        bundle_id: text("CFBundleIdentifier")
            .ok_or_else(|| report!("Identifiant d'app manquant"))?,
    })
}

fn open(ipa: &Path) -> Result<ZipArchive<File>, Report> {
    let file = File::open(ipa).context("Impossible d'ouvrir ce fichier")?;
    Ok(ZipArchive::new(file).context("Ce fichier n'est pas un IPA valide")?)
}

pub fn unpack(ipa: &Path) -> Result<App, Report> {
    let mut archive = open(ipa)?;
    let dir = tempfile::tempdir()?;
    archive.extract(dir.path())?;
    let payload = dir.path().join("Payload");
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

    pub fn summary(&self) -> Result<Summary, Report> {
        describe(&self.path, &self.info()?)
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
    use std::io::Write as _;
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
        let ipa = archive(dir.path(), "Payload/SideStore.app/Info.plist");
        assert_eq!(summary(&ipa).unwrap().bundle_id, "com.Ianvil.Ianvil");
        let app = unpack(&ipa).unwrap();
        app.embed_certificate("ABC", b"p12").unwrap();
        assert_eq!(app.summary().unwrap().bundle_id, "com.Ianvil.Ianvil");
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
        // A nested app is not the one to install.
        for entry in ["Ianvil.ipa", "Payload/A.app/PlugIns/B.app/Info.plist"] {
            assert!(summary(&archive(dir.path(), entry)).is_err(), "{entry}");
        }
        assert!(unpack(&archive(dir.path(), "Ianvil.ipa")).is_err());
        assert!(unpack(&dir.path().join("absent.ipa")).is_err());
    }
}
