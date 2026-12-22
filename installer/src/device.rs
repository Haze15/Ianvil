use std::io::Cursor;

use idevice::{
    IdeviceService,
    afc::opcode::AfcFopenMode,
    house_arrest::HouseArrestClient,
    installation_proxy::InstallationProxyClient,
    lockdown::LockdownClient,
    provider::UsbmuxdProvider,
    remote_pairing::{RemotePairingLockdownService, RpPairingFile},
    usbmuxd::{Connection, UsbmuxdAddr, UsbmuxdConnection, UsbmuxdDevice},
};
use plist::{Dictionary, Value};
use rootcause::prelude::*;

const LABEL: &str = "ianvil-installer";
/// Ianvil splits this file into its lockdown and remote pairing halves at launch.
const PAIRING_PATH: &str = "/Documents/ALTPairingFile.mobiledevicepairing";

#[derive(serde::Serialize)]
pub struct Info {
    udid: String,
    pub name: String,
    version: String,
    /// False until the user accepts this computer on the iPhone.
    trusted: bool,
}

pub struct Device {
    pub info: Info,
    pub provider: UsbmuxdProvider,
}

async fn usbmuxd() -> Result<UsbmuxdConnection, Report> {
    Ok(UsbmuxdConnection::default()
        .await
        .context(if cfg!(windows) {
            "Service Apple introuvable : installe « Appareils Apple » depuis le Microsoft Store"
        } else {
            "usbmuxd introuvable"
        })?)
}

pub async fn list() -> Result<Vec<Info>, Report> {
    let mut infos = Vec::new();
    for device in usb_devices().await? {
        // One device being unplugged must not hide the others.
        if let Ok(device) = connect(&device).await {
            infos.push(device.info);
        }
    }
    Ok(infos)
}

pub async fn open(udid: &str) -> Result<Device, Report> {
    let devices = usb_devices().await?;
    let device = devices
        .iter()
        .find(|d| d.udid == udid)
        .ok_or_else(|| report!("L'iPhone n'est plus branché"))?;
    let device = connect(device).await?;
    if !device.info.trusted {
        bail!("Déverrouille l'iPhone et touche « Se fier à cet ordinateur »");
    }
    Ok(device)
}

async fn usb_devices() -> Result<Vec<UsbmuxdDevice>, Report> {
    let mut devices = usbmuxd().await?.get_devices().await?;
    devices.retain(|d| matches!(d.connection_type, Connection::Usb));
    Ok(devices)
}

async fn connect(device: &UsbmuxdDevice) -> Result<Device, Report> {
    let provider = device.to_provider(UsbmuxdAddr::from_env_var()?, LABEL);
    let mut lockdown = LockdownClient::connect(&provider).await?;
    let info = Info {
        udid: device.udid.clone(),
        name: text(&mut lockdown, "DeviceName").await?,
        version: text(&mut lockdown, "ProductVersion").await?,
        trusted: usbmuxd().await?.get_pair_record(&device.udid).await.is_ok(),
    };
    Ok(Device { info, provider })
}

async fn text(lockdown: &mut LockdownClient, key: &str) -> Result<String, Report> {
    let value = lockdown.get_value(Some(key), None).await?;
    Ok(value
        .as_string()
        .ok_or_else(|| report!("{key} illisible"))?
        .to_string())
}

impl Device {
    /// The ID Ianvil got when it was signed.
    pub async fn installed_ianvil(&self) -> Result<String, Report> {
        let apps = InstallationProxyClient::connect(&self.provider)
            .await?
            .get_apps(Some("User"), None)
            .await?;
        apps.into_keys()
            .find(|id| is_ianvil(id))
            .ok_or_else(|| report!("Ianvil n'est pas installé sur cet iPhone"))
    }

    pub async fn pairing_file(&self) -> Result<Vec<u8>, Report> {
        let mut pairing = self.lockdown_pairing().await?;
        if supports_remote_pairing(&self.info.version) {
            let remote = self
                .remote_pairing()
                .await
                .context("L'iPhone a refusé le pairing : déverrouille-le et réessaie")?;
            pairing.extend(remote);
        }
        let mut bytes = Vec::new();
        Value::Dictionary(pairing).to_writer_xml(&mut bytes)?;
        Ok(bytes)
    }

    pub async fn place_pairing_file(&self, bundle_id: &str) -> Result<(), Report> {
        let bytes = self.pairing_file().await?;
        let mut documents = HouseArrestClient::connect(&self.provider)
            .await?
            .vend_documents(bundle_id)
            .await?;
        let mut file = documents.open(PAIRING_PATH, AfcFopenMode::Wr).await?;
        file.write_entire(&bytes).await?;
        file.close().await?;
        Ok(())
    }

    async fn lockdown_pairing(&self) -> Result<Dictionary, Report> {
        let mut record = usbmuxd().await?.get_pair_record(&self.info.udid).await?;
        record.udid = Some(self.info.udid.clone());

        // Lets Ianvil reach the device's own services through the local VPN.
        let mut lockdown = LockdownClient::connect(&self.provider).await?;
        lockdown.start_session(&record).await?;
        lockdown
            .set_value(
                "EnableWifiDebugging",
                true.into(),
                Some("com.apple.mobile.wireless_lockdown"),
            )
            .await?;
        dictionary(&record.serialize()?)
    }

    async fn remote_pairing(&self) -> Result<Dictionary, Report> {
        let service = RemotePairingLockdownService::connect(&self.provider).await?;
        let mut client = service.into_client(LABEL)?;
        let mut file = RpPairingFile::generate(LABEL);
        // Over USB the device is already trusted, so it takes this fixed PIN.
        client
            .connect(&mut file, async || "000000".to_string())
            .await?;
        dictionary(&file.to_bytes())
    }
}

fn dictionary(xml: &[u8]) -> Result<Dictionary, Report> {
    Value::from_reader(Cursor::new(xml))?
        .into_dictionary()
        .ok_or_else(|| report!("Fichier de pairing invalide"))
}

fn is_ianvil(bundle_id: &str) -> bool {
    let id = "com.Ianvil.Ianvil";
    // Signing appends the team ID.
    bundle_id
        .strip_prefix(id)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// Remote pairing files exist from iOS 17.4 on.
fn supports_remote_pairing(version: &str) -> bool {
    let mut parts = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    (parts.next().unwrap_or(0), parts.next().unwrap_or(0)) >= (17, 4)
}

#[cfg(test)]
mod tests {
    use super::{is_ianvil, supports_remote_pairing};

    #[test]
    fn finds_ianvil_whatever_the_team() {
        assert!(is_ianvil("com.Ianvil.Ianvil"));
        assert!(is_ianvil("com.Ianvil.Ianvil.ABCDE12345"));
        assert!(!is_ianvil("com.Ianvil.IanvilOther"));
        assert!(!is_ianvil("com.SideStore.SideStore.ABCDE12345"));
    }

    #[test]
    fn remote_pairing_starts_at_17_4() {
        for (version, expected) in [
            ("16.7.2", false),
            ("17.3.1", false),
            ("17.4", true),
            ("18", true),
            ("26.2", true),
        ] {
            assert_eq!(supports_remote_pairing(version), expected, "{version}");
        }
    }
}
