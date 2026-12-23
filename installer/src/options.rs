use std::{collections::BTreeMap, fs, path::Path};

use isideload::sideload::builder::ExtensionsBehavior;
use plist::{Dictionary, Value};
use rootcause::prelude::*;

use crate::ipa::{App, read_info};

/// Name and size of each icon written in the app, in the order the window sends them.
const ICONS: [&str; 4] = [
    "IanvilIcon60x60@2x.png",
    "IanvilIcon60x60@3x.png",
    "IanvilIcon76x76@2x~ipad.png",
    "IanvilIcon83.5x83.5@2x~ipad.png",
];

#[derive(Clone, Copy, Default, PartialEq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Extensions {
    /// Each one takes an App ID, and Apple limits those.
    #[default]
    Keep,
    /// They use the App ID of the main app.
    Share,
    Remove,
}

/// What the user changed in the app before it is signed.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
pub struct Options {
    name: Option<String>,
    bundle_id: Option<String>,
    icons: Option<[Vec<u8>; 4]>,
    extensions: Extensions,
    keep_watch: bool,
    pub more_memory: bool,
    /// New values in Info.plist; `None` removes the key.
    info: BTreeMap<String, Option<Value>>,
}

impl Options {
    pub fn extensions_behavior(&self) -> ExtensionsBehavior {
        match self.extensions {
            Extensions::Share => ExtensionsBehavior::ReuseMain,
            _ => ExtensionsBehavior::RegisterAll,
        }
    }

    pub fn apply(&self, app: &App) -> Result<(), Report> {
        if self.extensions == Extensions::Remove {
            for dir in ["PlugIns", "Extensions"] {
                remove_dir(&app.path.join(dir))?;
            }
        }
        if !self.keep_watch {
            for dir in ["Watch", "com.apple.WatchPlaceholder"] {
                remove_dir(&app.path.join(dir))?;
            }
        }

        let mut info = app.info()?;
        // Apple lists the devices the store sold the app to: iOS refuses to install it on others.
        info.remove("UISupportedDevices");
        for (key, value) in &self.info {
            match value {
                Some(value) => info.insert(key.clone(), value.clone()),
                None => info.remove(key),
            };
        }
        if let Some(name) = filled(&self.name) {
            info.insert("CFBundleDisplayName".into(), name.into());
            translate_name(&app.path, name)?;
        }
        if !info.contains_key("CFBundleName") {
            // isideload names the App ID after it.
            let name = info.get("CFBundleDisplayName").cloned();
            info.insert("CFBundleName".into(), name.unwrap_or("App".into()));
        }
        if let Some(icons) = &self.icons {
            set_icons(&app.path, &mut info, icons)?;
        }
        if let Some(id) = filled(&self.bundle_id) {
            rename(app, &mut info, id)?;
        }
        app.write_info(&info)
    }
}

fn filled(text: &Option<String>) -> Option<&str> {
    text.as_deref().map(str::trim).filter(|t| !t.is_empty())
}

fn remove_dir(dir: &Path) -> Result<(), Report> {
    if dir.is_dir() {
        fs::remove_dir_all(dir)?;
    }
    Ok(())
}

/// The name in a language folder wins over the one in Info.plist.
fn translate_name(app: &Path, name: &str) -> Result<(), Report> {
    for entry in fs::read_dir(app)? {
        let path = entry?.path();
        let strings = path.join("InfoPlist.strings");
        if path.extension().is_none_or(|e| e != "lproj") || !strings.is_file() {
            continue;
        }
        match plist::from_file::<_, Dictionary>(&strings) {
            Ok(mut texts) => {
                texts.insert("CFBundleDisplayName".into(), name.into());
                plist::to_file_binary(&strings, &texts)?;
            }
            // Info.plist holds the same texts in the main language.
            Err(_) => fs::remove_file(&strings)?,
        }
    }
    Ok(())
}

fn set_icons(app: &Path, info: &mut Dictionary, icons: &[Vec<u8>; 4]) -> Result<(), Report> {
    for (name, png) in ICONS.iter().zip(icons) {
        if !png.starts_with(b"\x89PNG") {
            bail!("Cette icône n'est pas une image PNG");
        }
        fs::write(app.join(name), png)?;
    }
    // These point to the old icon and would win.
    info.remove("CFBundleIconFile");
    info.remove("CFBundleIconFiles");
    for (key, files) in [
        ("CFBundleIcons", &["IanvilIcon60x60"][..]),
        (
            "CFBundleIcons~ipad",
            &["IanvilIcon60x60", "IanvilIcon76x76", "IanvilIcon83.5x83.5"][..],
        ),
    ] {
        let mut primary = Dictionary::new();
        let files = files.iter().map(|f| Value::from(*f)).collect();
        primary.insert("CFBundleIconFiles".into(), Value::Array(files));
        // The app's other icons stay available.
        let mut icons = match info.remove(key) {
            Some(Value::Dictionary(icons)) => icons,
            _ => Dictionary::new(),
        };
        icons.insert("CFBundlePrimaryIcon".into(), Value::Dictionary(primary));
        info.insert(key.into(), Value::Dictionary(icons));
    }
    Ok(())
}

fn rename(app: &App, info: &mut Dictionary, id: &str) -> Result<(), Report> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '.';
    if !id.chars().all(allowed) || id.split('.').any(str::is_empty) || !id.contains('.') {
        bail!(
            "Identifiant invalide : utilise des lettres, chiffres, tirets et points, comme com.exemple.app"
        );
    }
    let old = match info.insert("CFBundleIdentifier".into(), id.into()) {
        Some(Value::String(old)) => old,
        _ => bail!("Identifiant d'app manquant"),
    };
    // Extensions must stay under the ID of their app.
    for dir in ["PlugIns", "Extensions"] {
        let Ok(entries) = fs::read_dir(app.path.join(dir)) else {
            continue;
        };
        for entry in entries {
            let file = entry?.path().join("Info.plist");
            if !file.is_file() {
                continue;
            }
            let mut info = read_info(&file)?;
            let renamed = info
                .get("CFBundleIdentifier")
                .and_then(Value::as_string)
                .and_then(|e| e.strip_prefix(&old))
                .map(|rest| format!("{id}{rest}"));
            if let Some(renamed) = renamed {
                info.insert("CFBundleIdentifier".into(), renamed.into());
                plist::to_file_binary(&file, &info)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, entries: &[(&str, Value)]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let info: Dictionary = entries
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        plist::to_file_xml(path, &info).unwrap();
    }

    fn app() -> App {
        let app = App::empty();
        write(
            &app.path.join("Info.plist"),
            &[
                ("CFBundleIdentifier", "com.old.app".into()),
                ("CFBundleDisplayName", "Old".into()),
                ("MinimumOSVersion", "26.0".into()),
                ("CFBundleIconFile", "AppIcon".into()),
                (
                    "UISupportedDevices",
                    Value::Array(vec!["iPhone10,1".into()]),
                ),
            ],
        );
        for (file, id) in [
            ("PlugIns/A.appex", "com.old.app.widget"),
            ("Extensions/B.appex", "com.old.app.share"),
        ] {
            let file = app.path.join(file).join("Info.plist");
            write(&file, &[("CFBundleIdentifier", id.into())]);
        }
        write(
            &app.path.join("fr.lproj/InfoPlist.strings"),
            &[
                ("CFBundleDisplayName", "Vieux".into()),
                ("NSCameraUsageDescription", "Photo".into()),
            ],
        );
        fs::create_dir_all(app.path.join("en.lproj")).unwrap();
        fs::write(app.path.join("en.lproj/InfoPlist.strings"), b"\xff\xfe\"\0").unwrap();
        fs::create_dir_all(app.path.join("Watch/W.app")).unwrap();
        app
    }

    fn id(app: &App, file: &str) -> String {
        let info = read_info(&app.path.join(file).join("Info.plist")).unwrap();
        info.get("CFBundleIdentifier")
            .unwrap()
            .as_string()
            .unwrap()
            .into()
    }

    /// The same JSON as the window sends.
    fn options(json: serde_json::Value) -> Options {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn applies_every_setting() {
        let png = b"\x89PNG..".to_vec();
        let app = app();
        options(serde_json::json!({
            "name": " Neuf ", "bundle_id": "com.new.app", "icons": [png, png, png, png],
            "extensions": "share", "more_memory": true,
            "info": {
                "MinimumOSVersion": "15.0", "UIFileSharingEnabled": true, "Level": 3, "UISupportedDevices": null,
                "NSAppTransportSecurity": { "NSAllowsArbitraryLoads": true }, "UIDeviceFamily": [1, 2]
            }
        }))
        .apply(&app)
        .unwrap();

        let info = app.info().unwrap();
        let text = |key: &str| info.get(key).and_then(Value::as_string);
        assert_eq!(text("CFBundleDisplayName"), Some("Neuf"));
        assert_eq!(text("CFBundleName"), Some("Neuf"));
        assert_eq!(text("MinimumOSVersion"), Some("15.0"));
        assert_eq!(
            info.get("UIFileSharingEnabled"),
            Some(&Value::Boolean(true))
        );
        assert_eq!(info.get("Level").unwrap().as_signed_integer(), Some(3));
        assert_eq!(
            info.get("UIDeviceFamily").unwrap().as_array().unwrap()[1].as_signed_integer(),
            Some(2)
        );
        assert!(
            info.get("NSAppTransportSecurity")
                .unwrap()
                .as_dictionary()
                .is_some()
        );
        assert!(!info.contains_key("UISupportedDevices") && !info.contains_key("CFBundleIconFile"));
        assert!(app.path.join(ICONS[3]).is_file());
        assert_eq!(id(&app, "."), "com.new.app");
        assert_eq!(id(&app, "PlugIns/A.appex"), "com.new.app.widget");
        assert_eq!(id(&app, "Extensions/B.appex"), "com.new.app.share");
        assert!(!app.path.join("Watch").exists());
        let french: Dictionary =
            plist::from_file(app.path.join("fr.lproj/InfoPlist.strings")).unwrap();
        assert_eq!(
            french.get("CFBundleDisplayName").unwrap().as_string(),
            Some("Neuf")
        );
        assert_eq!(
            french.get("NSCameraUsageDescription").unwrap().as_string(),
            Some("Photo")
        );
        assert!(!app.path.join("en.lproj/InfoPlist.strings").exists());
    }

    #[test]
    fn changes_nothing_else_by_default() {
        let app = app();
        options(serde_json::json!({ "keep_watch": true }))
            .apply(&app)
            .unwrap();
        assert_eq!(id(&app, "PlugIns/A.appex"), "com.old.app.widget");
        assert!(app.path.join("Watch").exists());
        assert!(app.path.join("en.lproj/InfoPlist.strings").exists());
        assert!(app.info().unwrap().contains_key("CFBundleIconFile"));
    }

    #[test]
    fn removes_extensions_and_refuses_bad_ids() {
        let app = app();
        options(serde_json::json!({ "extensions": "remove" }))
            .apply(&app)
            .unwrap();
        assert!(!app.path.join("PlugIns").exists() && !app.path.join("Extensions").exists());
        for bad in ["app", "com..app", "com.é.app", "com.app.", "com/app.x"] {
            let options = options(serde_json::json!({ "bundle_id": bad }));
            assert!(options.apply(&app).is_err(), "{bad}");
        }
    }
}
