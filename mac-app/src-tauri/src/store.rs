//! Pairing secrets live in the macOS Keychain, never in a file.

use bridge_core::b64;
use serde::{Deserialize, Serialize};

const SERVICE: &str = "uz.bellissimo.smsbridge";
const ACCOUNT: &str = "pairing-v1";

#[derive(Serialize, Deserialize)]
pub struct StoredPairing {
    pub pid: String,
    pub mac_secret: String,
    pub phone_pub: String,
    pub token: String,
    pub relay_url: String,
    pub phone_name: String,
}

pub struct Pairing {
    pub pid: String,
    pub mac_secret: [u8; 32],
    pub phone_pub: [u8; 32],
    pub token: [u8; 32],
    pub relay_url: String,
    pub phone_name: String,
}

impl Pairing {
    fn to_stored(&self) -> StoredPairing {
        StoredPairing {
            pid: self.pid.clone(),
            mac_secret: b64::encode(&self.mac_secret),
            phone_pub: b64::encode(&self.phone_pub),
            token: b64::encode(&self.token),
            relay_url: self.relay_url.clone(),
            phone_name: self.phone_name.clone(),
        }
    }

    fn from_stored(s: StoredPairing) -> Option<Self> {
        Some(Self {
            pid: s.pid,
            mac_secret: b64::decode_array(&s.mac_secret)?,
            phone_pub: b64::decode_array(&s.phone_pub)?,
            token: b64::decode_array(&s.token)?,
            relay_url: s.relay_url,
            phone_name: s.phone_name,
        })
    }
}

fn entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, ACCOUNT).map_err(|e| format!("Keychain unavailable: {e}"))
}

pub fn load() -> Option<Pairing> {
    let raw = match entry().ok()?.get_password() {
        Ok(raw) => raw,
        Err(keyring::Error::NoEntry) => return None,
        Err(e) => {
            tracing::warn!(error = %e, "could not read pairing from Keychain");
            return None;
        }
    };
    serde_json::from_str(&raw).ok().and_then(Pairing::from_stored)
}

pub fn save(pairing: &Pairing) -> Result<(), String> {
    let json = serde_json::to_string(&pairing.to_stored()).map_err(|e| e.to_string())?;
    entry()?.set_password(&json).map_err(|e| format!("Could not save pairing to Keychain: {e}"))
}

pub fn clear() -> Result<(), String> {
    match entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("Could not remove pairing from Keychain: {e}")),
    }
}
