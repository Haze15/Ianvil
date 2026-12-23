use std::{io::Cursor, time::Duration};

use idevice::{
    IdeviceService,
    afc::opcode::AfcFopenMode,
    house_arrest::HouseArrestClient,
    installation_proxy::InstallationProxyClient,
    lockdown::LockdownClient,
    pairing_file::PairingFile,
    provider::UsbmuxdProvider,
    remote_pairing::{RemotePairingLockdownService, RpPairingFile},
    usbmuxd::{Connection, UsbmuxdAddr, UsbmuxdConnection, UsbmuxdDevice},
};
use plist::{Dictionary, Value};
use rootcause::prelude::*;

const LABEL: &str = "ianvil-installer";
/// An iPhone that left the Wi-Fi can stay listed for a while, and would block the others.
const WIFI_TIMEOUT: Duration = Duration::from_secs(5);
/// Ianvil splits this file into its lockdown and remote pairing halves at launch.
const PAIRING_PATH: &str = "/Documents/ALTPairingFile.mobiledevicepairing";

#[derive(serde::Serialize)]
pub struct Info {
    udid: String,
    pub name: String,
    version: String,
    /// False until the user accepts this computer on the iPhone.
    trusted: bool,
    wifi: bool,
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
    for device in devices().await? {
        // Listed once per connection.
        if infos.iter().any(|i: &Info| i.udid == device.udid) {
            continue;
        }
        // One device being unplugged must not hide the others.
        if let Ok(device) = connect(&device).await {
            infos.push(device.info);
        }
    }
    Ok(infos)
}

pub async fn open(udid: &str) -> Result<Device, Report> {
    let mut failure =
        report!("iPhone introuvable : branche-le, ou déverrouille-le sur le même Wi-Fi que ce PC");
    for device in devices().await?.iter().filter(|d| d.udid == udid) {
        match connect(device).await {
            Ok(device) if device.info.trusted => return Ok(device),
            Ok(_) => bail!("Déverrouille l'iPhone et touche « Se fier à cet ordinateur »"),
            Err(e) => failure = e,
        }
    }
    Err(failure)
}

/// The cable comes first: it is faster than Wi-Fi.
async fn devices() -> Result<Vec<UsbmuxdDevice>, Report> {
    let mut devices = usbmuxd().await?.get_devices().await?;
    devices.sort_by_key(is_wifi);
    Ok(devices)
}

/// Not only `Connection::Network`: idevice does not know every form of address that Apple sends.
fn is_wifi(device: &UsbmuxdDevice) -> bool {
    !matches!(device.connection_type, Connection::Usb)
}

async fn connect(device: &UsbmuxdDevice) -> Result<Device, Report> {
    if !is_wifi(device) {
        return describe(device).await;
    }
    tokio::time::timeout(WIFI_TIMEOUT, describe(device))
        .await
        .context("L'iPhone ne répond pas en Wi-Fi : déverrouille-le, ou branche-le")?
}

async fn describe(device: &UsbmuxdDevice) -> Result<Device, Report> {
    let provider = device.to_provider(UsbmuxdAddr::from_env_var()?, LABEL);
    let record = usbmuxd().await?.get_pair_record(&device.udid).await;
    let mut lockdown = LockdownClient::connect(&provider).await?;
    let wifi = is_wifi(device);
    let trusted = record.is_ok();
    if wifi {
        lockdown.start_session(&record?).await?;
    }
    let info = Info {
        udid: device.udid.clone(),
        name: text(&mut lockdown, "DeviceName").await?,
        version: text(&mut lockdown, "ProductVersion").await?,
        trusted,
        wifi,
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
                .context("L'iPhone a refusé le pairing : déverrouille-le et réessaie, par câble si tu es en Wi-Fi")?;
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
        // Lets Ianvil reach the device's own services through the local VPN.
        let mut record = self.allow_wireless("EnableWifiDebugging").await?;
        record.udid = Some(self.info.udid.clone());
        dictionary(&record.serialize()?)
    }

    /// Same setting as "show this iPhone when on Wi-Fi" in Apple's own apps.
    pub async fn enable_wifi(&self) -> Result<(), Report> {
        self.allow_wireless("EnableWifiConnections").await?;
        Ok(())
    }

    async fn allow_wireless(&self, key: &str) -> Result<PairingFile, Report> {
        let record = usbmuxd().await?.get_pair_record(&self.info.udid).await?;
        let mut lockdown = LockdownClient::connect(&self.provider).await?;
        lockdown.start_session(&record).await?;
        lockdown
            .set_value(key, true.into(), Some("com.apple.mobile.wireless_lockdown"))
            .await?;
        Ok(record)
    }

    async fn remote_pairing(&self) -> Result<Dictionary, Report> {
        let service = RemotePairingLockdownService::connect(&self.provider).await?;
        let mut client = service.into_client(LABEL)?;
        let mut file = RpPairingFile::generate(LABEL);
        // The device already trusts this computer, so it takes this fixed PIN.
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

pub fn is_ianvil(bundle_id: &str) -> bool {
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
