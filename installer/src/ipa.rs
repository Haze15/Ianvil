use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

use plist::{Dictionary, Value};
use rootcause::prelude::*;
use tempfile::TempDir;
use zip::ZipArchive;

use crate::device;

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
    pub ianvil: bool,
    extensions: usize,
    watch: bool,
    /// Info.plist, without the values that JSON cannot carry back.
    info: serde_json::Map<String, serde_json::Value>,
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
    let mut summary = describe(ipa, &info)?;
    let root = entry.trim_end_matches("Info.plist");
    for name in archive.file_names().filter_map(Result::ok) {
        let Some(name) = name.strip_prefix(root) else {
            continue;
        };
        summary.watch |= name.starts_with("Watch/");
        summary.extensions += usize::from(
            (name.starts_with("PlugIns/") || name.starts_with("Extensions/"))
                && name.ends_with(".appex/Info.plist")
                && name.matches('/').count() == 2,
        );
    }
    Ok(summary)
}

fn describe(path: &Path, info: &Dictionary) -> Result<Summary, Report> {
    let text = |key: &str| info.get(key).and_then(Value::as_string).map(str::to_string);
    let bundle_id =
        text("CFBundleIdentifier").ok_or_else(|| report!("Identifiant d'app manquant"))?;
    Ok(Summary {
        path: path.into(),
        name: text("CFBundleDisplayName")
            .or_else(|| text("CFBundleName"))
            .unwrap_or_default(),
        version: text("CFBundleShortVersionString").unwrap_or_default(),
        ianvil: device::is_ianvil(&bundle_id),
        bundle_id,
        extensions: 0,
        watch: false,
        info: info
            .iter()
            .filter(|(_, value)| fits_json(value))
            .map(|(key, value)| Ok((key.clone(), serde_json::to_value(value)?)))
            .collect::<Result<_, serde_json::Error>>()?,
    })
}

fn fits_json(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().all(fits_json),
        Value::Dictionary(entries) => entries.values().all(fits_json),
        Value::Boolean(_) | Value::Integer(_) | Value::Real(_) | Value::String(_) => true,
        _ => false,
    }
}

pub fn read_info(path: &Path) -> Result<Dictionary, Report> {
    Ok(plist::from_file(path).context("Info.plist illisible")?)
}

/// Apps from the App Store are encrypted for the account that got them: signing cannot open them.
fn is_encrypted(binary: &[u8]) -> bool {
    let word = |at: usize| Some(<[u8; 4]>::try_from(binary.get(at..at + 4)?).unwrap());
    let little = |at: usize| word(at).map(u32::from_le_bytes);
    let big = |at: usize| word(at).map(|b| u32::from_be_bytes(b) as usize);
    let slices: Vec<usize> = match big(0) {
        // One binary per processor, each at its own offset.
        Some(0xcafe_babe) => (0..big(4).unwrap_or(0).min(16))
            .filter_map(|i| big(8 + i * 20 + 8))
            .collect(),
        _ => vec![0],
    };
    slices.into_iter().any(|start| {
        let mut at = match little(start) {
            Some(0xfeed_facf) => start + 32,
            Some(0xfeed_face) => start + 28,
            _ => return false,
        };
        for _ in 0..little(start + 16).unwrap_or(0) {
            // LC_ENCRYPTION_INFO and LC_ENCRYPTION_INFO_64.
            if matches!(little(at), Some(0x21 | 0x2c)) {
                return little(at + 16).is_some_and(|id| id != 0);
            }
            match little(at + 4) {
                Some(size) if size > 0 => at += size as usize,
                _ => return false,
            }
        }
        false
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
    pub fn info(&self) -> Result<Dictionary, Report> {
        read_info(&self.path.join("Info.plist"))
    }

    pub fn write_info(&self, info: &Dictionary) -> Result<(), Report> {
        Ok(plist::to_file_binary(self.path.join("Info.plist"), info)?)
    }

    pub fn check_encryption(&self) -> Result<(), Report> {
        let info = self.info()?;
        let name = info
            .get("CFBundleExecutable")
            .and_then(Value::as_string)
            .ok_or_else(|| report!("Cette app n'a pas de programme"))?;
        let binary = fs::read(self.path.join(name)).context("Le programme de l'app manque")?;
        if is_encrypted(&binary) {
            bail!(
                "Cette app vient de l'App Store et reste chiffrée : elle ne peut pas être signée"
            );
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn empty() -> Self {
        let dir = tempfile::tempdir().unwrap();
        App {
            path: dir.path().into(),
            _dir: dir,
        }
    }

    pub fn summary(&self) -> Result<Summary, Report> {
        describe(&self.path, &self.info()?)
    }

    /// Where Ianvil looks for its own certificate: `Bundle+AltStore.swift`.
    pub fn embed_certificate(&self, serial: &str, p12: &[u8]) -> Result<(), Report> {
        let mut info = self.info()?;
        info.insert("ALTCertificateID".into(), serial.into());
        self.write_info(&info)?;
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
    fn spots_encrypted_programs() {
        let program = |id: u32| {
            let words = [
                0xfeed_facf,
                0,
                0,
                2,
                2,
                0,
                0,
                0,
                0x19,
                8,
                0x2c,
                24,
                0,
                0,
                id,
                0,
            ];
            words
                .iter()
                .flat_map(|w: &u32| w.to_le_bytes())
                .collect::<Vec<u8>>()
        };
        let fat = |id: u32| {
            let head = [0xcafe_babe, 1, 0, 0, 28, 64, 0_u32];
            let mut bytes: Vec<u8> = head.iter().flat_map(|w| w.to_be_bytes()).collect();
            bytes.extend(program(id));
            bytes
        };
        assert!(is_encrypted(&program(1)) && is_encrypted(&fat(1)));
        assert!(!is_encrypted(&program(0)) && !is_encrypted(&fat(0)));
        assert!(!is_encrypted(&program(1)[..30]) && !is_encrypted(b""));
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
