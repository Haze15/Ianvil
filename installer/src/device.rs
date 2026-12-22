use std::io::Cursor;

use idevice::{
    IdeviceService,
    afc::opcode::AfcFopenMode,
    house_arrest::HouseArrestClient,
    lockdown::LockdownClient,
    provider::UsbmuxdProvider,
    remote_pairing::{RemotePairingLockdownService, RpPairingFile},
    usbmuxd::{Connection, UsbmuxdAddr, UsbmuxdConnection},
};
use plist::{Dictionary, Value};
use rootcause::prelude::*;

use crate::prompt;

const LABEL: &str = "ianvil-installer";
/// Ianvil splits this file into its lockdown and remote pairing halves at launch.
const PAIRING_PATH: &str = "/Documents/ALTPairingFile.mobiledevicepairing";

pub struct Device {
    pub name: String,
    pub version: String,
    pub provider: UsbmuxdProvider,
    pub udid: String,
}

async fn usbmuxd() -> Result<UsbmuxdConnection, Report> {
    Ok(UsbmuxdConnection::default()
        .await
        .context(if cfg!(windows) {
            "Service Apple introuvable : installe « Appareils Apple » ou iTunes, puis relance"
        } else {
            "usbmuxd introuvable"
        })?)
}

pub async fn select() -> Result<Device, Report> {
    let mut devices = usbmuxd().await?.get_devices().await?;
    devices.retain(|d| matches!(d.connection_type, Connection::Usb));
    let chosen = match devices.len() {
        0 => bail!("Aucun iPhone branché en USB"),
        1 => 0,
        n => {
            println!("Plusieurs appareils :");
            for (i, d) in devices.iter().enumerate() {
                println!("  {}  {}", i + 1, d.udid);
            }
            prompt::index("Lequel ?", n)?
        }
    };
    let udid = devices[chosen].udid.clone();
    let provider = devices[chosen].to_provider(UsbmuxdAddr::from_env_var()?, LABEL);

    // Fails now, not after the login, when the computer is not trusted yet.
    usbmuxd()
        .await?
        .get_pair_record(&udid)
        .await
        .context("Déverrouille l'iPhone, touche « Se fier à cet ordinateur », puis relance")?;

    let mut lockdown = LockdownClient::connect(&provider).await?;
    let name = text(&mut lockdown, "DeviceName").await?;
    let version = text(&mut lockdown, "ProductVersion").await?;
    Ok(Device {
        name,
        version,
        provider,
        udid,
    })
}

async fn text(lockdown: &mut LockdownClient, key: &str) -> Result<String, Report> {
    let value = lockdown.get_value(Some(key), None).await?;
    Ok(value
        .as_string()
        .ok_or_else(|| report!("{key} illisible"))?
        .to_string())
}

impl Device {
    pub async fn place_pairing_file(&self, bundle_id: &str) -> Result<(), Report> {
        let mut pairing = self.lockdown_pairing().await?;
        if supports_remote_pairing(&self.version) {
            pairing.extend(self.remote_pairing().await?);
        }
        let mut bytes = Vec::new();
        Value::Dictionary(pairing).to_writer_xml(&mut bytes)?;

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
        let mut record = usbmuxd().await?.get_pair_record(&self.udid).await?;
        record.udid = Some(self.udid.clone());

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

/// Remote pairing files exist from iOS 17.4 on.
fn supports_remote_pairing(version: &str) -> bool {
    let mut parts = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    (parts.next().unwrap_or(0), parts.next().unwrap_or(0)) >= (17, 4)
}

#[cfg(test)]
mod tests {
    use super::supports_remote_pairing;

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
