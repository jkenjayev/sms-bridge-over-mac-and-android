//! JSON messages carried inside sealed frames, plus the QR pairing payload.

use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

/// Messages older than this are dropped, which limits replay of captured frames.
pub const MAX_MESSAGE_AGE_MS: i64 = 24 * 60 * 60 * 1000;
/// Phone clocks drift; allow a little future skew.
pub const MAX_FUTURE_SKEW_MS: i64 = 5 * 60 * 1000;
/// mDNS service type the Mac advertises on the local network.
pub const MDNS_SERVICE_TYPE: &str = "_smsbridge._tcp.local.";
pub const DEFAULT_LAN_PORT: u16 = 48484;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    pub id: String,
    pub ts: i64,
    #[serde(flatten)]
    pub payload: Payload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Payload {
    /// Phone -> Mac: a new incoming SMS (multi-part messages already joined).
    SmsReceived {
        address: String,
        #[serde(default)]
        contact_name: Option<String>,
        body: String,
        received_at: i64,
    },
    /// Mac -> phone: send an SMS.
    SendSms { request_id: String, address: String, body: String },
    /// Phone -> Mac: outcome of a `SendSms`.
    SendResult {
        request_id: String,
        ok: bool,
        #[serde(default)]
        error: Option<String>,
    },
    /// Mac -> phone: pairing accepted.
    PairOk { mac_name: String },
    Ping,
    Pong,
}

impl Envelope {
    pub fn new(payload: Payload) -> Self {
        Self { id: new_id(), ts: now_ms(), payload }
    }

    /// True when the timestamp is inside the accepted window.
    pub fn is_fresh(&self, now: i64) -> bool {
        self.ts >= now - MAX_MESSAGE_AGE_MS && self.ts <= now + MAX_FUTURE_SKEW_MS
    }
}

/// Plaintext body of the pair-request frame. Contains public data only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PairRequest {
    /// Phone X25519 public key, base64url.
    pub phone_pub: String,
    pub device_name: String,
    /// HMAC-SHA256(pairing token, phone public key), base64url.
    pub proof: String,
}

/// Contents of the QR code the Mac shows. Short keys keep the code small.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PairingQr {
    pub v: u8,
    /// Pair id: room name on the relay and mDNS filter on the LAN.
    pub pid: String,
    /// Mac X25519 public key, base64url.
    pub mpk: String,
    /// One-time pairing token, base64url. Used as HKDF salt and proof key.
    pub tok: String,
    /// Relay base URL (wss://...), empty for LAN-only.
    pub relay: String,
    pub port: u16,
    pub name: String,
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn new_id() -> String {
    crate::b64::encode(&crate::crypto::random_bytes::<16>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_format_matches_android() {
        let env = Envelope {
            id: "abc".into(),
            ts: 1,
            payload: Payload::SmsReceived {
                address: "+998XXXXXXXXX".into(),
                contact_name: None,
                body: "hi".into(),
                received_at: 2,
            },
        };
        let json: serde_json::Value = serde_json::to_value(&env).unwrap();
        assert_eq!(json["type"], "sms_received");
        assert_eq!(json["address"], "+998XXXXXXXXX");
        assert_eq!(serde_json::from_value::<Envelope>(json).unwrap(), env);

        let ping: Envelope = serde_json::from_str(r#"{"id":"x","ts":5,"type":"ping"}"#).unwrap();
        assert_eq!(ping.payload, Payload::Ping);
        let missing_name: Envelope = serde_json::from_str(
            r#"{"id":"x","ts":5,"type":"sms_received","address":"a","body":"b","received_at":1}"#,
        )
        .unwrap();
        assert!(matches!(missing_name.payload, Payload::SmsReceived { contact_name: None, .. }));
    }

    #[test]
    fn freshness_window() {
        let env = Envelope { id: "a".into(), ts: 1_000_000_000, payload: Payload::Ping };
        assert!(env.is_fresh(1_000_000_000));
        assert!(!env.is_fresh(1_000_000_000 + MAX_MESSAGE_AGE_MS + 1));
        assert!(!env.is_fresh(1_000_000_000 - MAX_FUTURE_SKEW_MS - 1));
    }
}
