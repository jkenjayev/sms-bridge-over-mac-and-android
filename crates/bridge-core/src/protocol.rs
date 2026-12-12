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
    /// Phone -> Mac: a phone call changed state. Only call control travels over the link;
    /// the voice itself stays on the phone.
    CallState {
        call_id: String,
        phase: CallPhase,
        incoming: bool,
        #[serde(default)]
        address: Option<String>,
        #[serde(default)]
        contact_name: Option<String>,
    },
    /// Mac -> phone: answer, decline or end the current call, or dial a number.
    CallAction {
        action: CallCommand,
        #[serde(default)]
        address: Option<String>,
    },
    /// Either way: short text the user copied, for the other device's clipboard.
    /// At most `clip::MAX_CLIP_CHARS` characters; the receiver checks again.
    ClipboardText { text: String },
    /// Mac -> phone: pairing accepted.
    PairOk { mac_name: String },
    /// Either way: the envelope with id `ack_id` arrived and was handled (or was a duplicate).
    /// Sent only for messages that must not be lost (see [`Payload::needs_ack`]); the sender
    /// keeps such a message and sends it again on the next connection until it is acknowledged.
    Ack { ack_id: String },
    Ping,
    Pong,
}

impl Payload {
    /// Messages that must survive a dropped connection. Everything else is either stale within
    /// seconds (call state, pings) or answered at once in the UI (clipboard), so it is sent once.
    pub fn needs_ack(&self) -> bool {
        matches!(self, Payload::SmsReceived { .. } | Payload::SendResult { .. } | Payload::SendSms { .. })
    }
}

/// Where a call is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallPhase {
    Ringing,
    Active,
    Ended,
    Missed,
}

impl CallPhase {
    /// True while the call still needs attention (ringing or in progress).
    pub fn is_live(self) -> bool {
        matches!(self, CallPhase::Ringing | CallPhase::Active)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallCommand {
    Answer,
    Decline,
    Hangup,
    Dial,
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
    fn call_messages_wire_format() {
        let state: Envelope = serde_json::from_str(
            r#"{"id":"x","ts":5,"type":"call_state","call_id":"c1","phase":"ringing","incoming":true,"address":"+1234"}"#,
        )
        .unwrap();
        assert_eq!(
            state.payload,
            Payload::CallState {
                call_id: "c1".into(),
                phase: CallPhase::Ringing,
                incoming: true,
                address: Some("+1234".into()),
                contact_name: None,
            }
        );
        let action = Envelope::new(Payload::CallAction { action: CallCommand::Dial, address: Some("+1234".into()) });
        let json = serde_json::to_value(&action).unwrap();
        assert_eq!(json["type"], "call_action");
        assert_eq!(json["action"], "dial");
        assert!(serde_json::from_str::<Envelope>(r#"{"id":"x","ts":5,"type":"call_action","action":"explode"}"#).is_err());
        assert!(CallPhase::Active.is_live() && !CallPhase::Missed.is_live());
    }

    #[test]
    fn ack_wire_format_and_which_messages_need_one() {
        let ack: Envelope = serde_json::from_str(r#"{"id":"x","ts":5,"type":"ack","ack_id":"m1"}"#).unwrap();
        assert_eq!(ack.payload, Payload::Ack { ack_id: "m1".into() });
        let json = serde_json::to_value(Envelope::new(Payload::Ack { ack_id: "m2".into() })).unwrap();
        assert_eq!(json["type"], "ack");
        assert_eq!(json["ack_id"], "m2");

        let sms = Payload::SmsReceived { address: "a".into(), contact_name: None, body: "b".into(), received_at: 1 };
        assert!(sms.needs_ack());
        assert!(Payload::SendSms { request_id: "r".into(), address: "a".into(), body: "b".into() }.needs_ack());
        assert!(Payload::SendResult { request_id: "r".into(), ok: true, error: None }.needs_ack());
        for p in [Payload::Ping, Payload::Pong, Payload::Ack { ack_id: "m".into() }, Payload::ClipboardText { text: "t".into() }] {
            assert!(!p.needs_ack(), "{p:?}");
        }
    }

    #[test]
    fn clipboard_text_wire_format() {
        let env = Envelope::new(Payload::ClipboardText { text: "482913".into() });
        let json = serde_json::to_value(&env).unwrap();
        assert_eq!(json["type"], "clipboard_text");
        assert_eq!(json["text"], "482913");
        let parsed: Envelope =
            serde_json::from_str(r#"{"id":"x","ts":5,"type":"clipboard_text","text":"hello"}"#).unwrap();
        assert_eq!(parsed.payload, Payload::ClipboardText { text: "hello".into() });
        assert!(serde_json::from_str::<Envelope>(r#"{"id":"x","ts":5,"type":"clipboard_text"}"#).is_err());
    }

    #[test]
    fn freshness_window() {
        let env = Envelope { id: "a".into(), ts: 1_000_000_000, payload: Payload::Ping };
        assert!(env.is_fresh(1_000_000_000));
        assert!(!env.is_fresh(1_000_000_000 + MAX_MESSAGE_AGE_MS + 1));
        assert!(!env.is_fresh(1_000_000_000 - MAX_FUTURE_SKEW_MS - 1));
    }
}
