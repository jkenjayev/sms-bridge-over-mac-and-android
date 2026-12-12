//! Shared app state. Messages are kept in memory only and vanish when the app quits.

use crate::calls::UiCall;
use crate::delivery::{Outbox, Pending};
use crate::store::{self, Pairing};
use bridge_core::crypto::{self, SessionKey};
use bridge_core::frame::Frame;
use bridge_core::link::LinkMode;
use bridge_core::protocol::{Envelope, Payload};
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};

const MAX_MESSAGES: usize = 2_000;
const MAX_SEEN_IDS: usize = 4_096;
pub const PAIRING_TTL: Duration = Duration::from_secs(10 * 60);
/// The phone pings every 30 s; after this long without a frame over the relay we call it offline.
const RELAY_PHONE_TIMEOUT: Duration = Duration::from_secs(75);

/// Where the background tasks should be listening right now.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub pid: String,
    pub lan_tag: String,
    pub ble_tag: [u8; 12],
    pub relay_url: String,
}

pub struct PendingPairing {
    pub pid: String,
    pub mac_secret: [u8; 32],
    pub token: [u8; 32],
    pub relay_url: String,
    pub created: Instant,
    /// The same moment as wall-clock time, so the UI can count down to expiry.
    pub created_ms: i64,
}

pub struct Active {
    pub pairing: Pairing,
    pub key: SessionKey,
}

#[derive(Clone, Serialize)]
pub struct UiMessage {
    pub id: String,
    pub address: String,
    pub contact_name: Option<String>,
    pub body: String,
    pub at: i64,
    /// "in" for received, "out" for sent from the Mac.
    pub direction: &'static str,
    pub otp: Option<String>,
    /// For outgoing: "sending", "sent" or "failed".
    pub status: Option<String>,
    /// True when the code was put on the clipboard automatically on arrival.
    pub auto_copied: bool,
}

#[derive(Clone, Serialize)]
pub struct Status {
    pub paired: bool,
    pub pairing: bool,
    pub phone_name: Option<String>,
    /// The link in use right now: "wifi", "usb", "bluetooth", "relay" or "offline".
    pub link: &'static str,
    /// The link the user selected: "wifi", "usb" or "bluetooth".
    pub mode: &'static str,
    /// What the selected link is doing or what is missing (for example "adb not found").
    pub hint: Option<String>,
    pub relay_url: Option<String>,
    /// Where things stand, for loaders and steps in the UI: "unpaired", "waiting_for_scan"
    /// (code shown, no phone yet), "pairing" (phone reached us, finishing), "connecting"
    /// (paired, no link) or "connected".
    pub phase: &'static str,
    /// When the current link state (a link, or offline) began, as epoch ms. Only when paired.
    pub since_ms: Option<i64>,
    /// When the pairing code on screen stops working, as epoch ms.
    pub pairing_expires_ms: Option<i64>,
}

/// The phase shown in the UI. Pure so it can be tested.
pub fn phase_of(paired: bool, code_shown: bool, phone_reached_us: bool, link: &str) -> &'static str {
    match (paired, code_shown) {
        (true, _) if link == "offline" => "connecting",
        (true, _) => "connected",
        (false, true) if phone_reached_us => "pairing",
        (false, true) => "waiting_for_scan",
        (false, false) => "unpaired",
    }
}

#[derive(Default)]
struct Inner {
    active: Option<Active>,
    pending: Option<PendingPairing>,
    messages: VecDeque<UiMessage>,
    seen: VecDeque<String>,
    seen_set: HashSet<String>,
    links: HashMap<Transport, (u64, mpsc::Sender<Vec<u8>>)>,
    hints: HashMap<LinkMode, String>,
    relay: Option<mpsc::Sender<Vec<u8>>>,
    relay_phone_seen: Option<Instant>,
    latest_otp: Option<String>,
    call: Option<UiCall>,
    /// Sent messages the phone has not acknowledged yet (see `delivery.rs`).
    unacked: Outbox,
    /// The link last reported in `status()` and since when (epoch ms).
    shown_link: Option<(&'static str, i64)>,
}

pub struct AppState {
    inner: Mutex<Inner>,
    target_tx: watch::Sender<Option<Target>>,
    mode_tx: watch::Sender<LinkMode>,
}

/// How a frame reached the Mac. `Wifi` and `Usb` both arrive at the local server;
/// they are told apart by where the connection came from (see `lan.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Transport {
    Wifi,
    Usb,
    Bluetooth,
    Relay,
}

impl Transport {
    pub fn as_str(self) -> &'static str {
        match self {
            Transport::Wifi => "wifi",
            Transport::Usb => "usb",
            Transport::Bluetooth => "bluetooth",
            Transport::Relay => "relay",
        }
    }

    fn of_mode(mode: LinkMode) -> Transport {
        match mode {
            LinkMode::Wifi => Transport::Wifi,
            LinkMode::Usb => Transport::Usb,
            LinkMode::Bluetooth => Transport::Bluetooth,
            LinkMode::Relay => Transport::Relay,
        }
    }
}

/// The link the user selected comes first, then the other direct links, and the relay last.
pub fn preference_order(selected: LinkMode) -> Vec<Transport> {
    let mut order = vec![Transport::of_mode(selected)];
    for t in [Transport::Wifi, Transport::Usb, Transport::Bluetooth, Transport::Relay] {
        if !order.contains(&t) {
            order.push(t);
        }
    }
    order
}

impl AppState {
    pub fn load() -> Self {
        let mut active = None;
        if let Some(pairing) = store::load() {
            match SessionKey::derive(&pairing.mac_secret, &pairing.phone_pub, &pairing.token) {
                Ok(key) => active = Some(Active { pairing, key }),
                Err(e) => tracing::warn!(error = %e, "stored pairing is invalid, ignoring it"),
            }
        }
        Self::from_parts(active, crate::prefs::load_mode())
    }

    pub fn from_parts(active: Option<Active>, mode: LinkMode) -> Self {
        let inner = Inner { active, ..Inner::default() };
        let target = target_of(&inner);
        Self {
            inner: Mutex::new(inner),
            target_tx: watch::Sender::new(target),
            mode_tx: watch::Sender::new(selectable(mode)),
        }
    }

    // ---- link selection ----

    pub fn mode(&self) -> LinkMode {
        *self.mode_tx.borrow()
    }

    pub fn subscribe_mode(&self) -> watch::Receiver<LinkMode> {
        self.mode_tx.subscribe()
    }

    /// Records the user's choice and wakes the background tasks. The relay can't be selected.
    pub fn set_mode(&self, mode: LinkMode) -> Result<(), String> {
        if mode == LinkMode::Relay {
            return Err("Choose Wi-Fi, USB or Bluetooth. The relay is only a fallback.".into());
        }
        crate::prefs::save_mode(mode)?;
        self.mode_tx.send_replace(mode);
        Ok(())
    }

    /// Sets (or clears) the hint for a link. Returns true if it changed.
    pub fn set_hint(&self, mode: LinkMode, hint: Option<String>) -> bool {
        let mut inner = self.lock();
        match hint {
            Some(h) => inner.hints.insert(mode, h.clone()).as_ref() != Some(&h),
            None => inner.hints.remove(&mode).is_some(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn subscribe_target(&self) -> watch::Receiver<Option<Target>> {
        self.target_tx.subscribe()
    }

    fn retarget(&self, inner: &Inner) {
        let target = target_of(inner);
        self.target_tx.send_if_modified(|current| {
            if *current == target {
                false
            } else {
                *current = target;
                true
            }
        });
    }

    pub fn current_lan_tag(&self) -> Option<String> {
        self.target_tx.borrow().as_ref().map(|t| t.lan_tag.clone())
    }

    // ---- pairing ----

    pub fn begin_pairing(&self, relay_url: String) -> Result<bridge_core::protocol::PairingQr, String> {
        let mut inner = self.lock();
        if inner.active.is_some() {
            return Err("Unpair the current phone first.".into());
        }
        let mac_secret = crypto::generate_secret();
        let token = crypto::random_bytes::<32>();
        let pid = bridge_core::b64::encode(&crypto::random_bytes::<16>());
        let qr = bridge_core::protocol::PairingQr {
            v: 1,
            pid: pid.clone(),
            mpk: bridge_core::b64::encode(&crypto::public_from_secret(&mac_secret)),
            tok: bridge_core::b64::encode(&token),
            relay: relay_url.clone(),
            port: bridge_core::protocol::DEFAULT_LAN_PORT,
            name: mac_name(),
        };
        inner.pending = Some(PendingPairing {
            pid,
            mac_secret,
            token,
            relay_url,
            created: Instant::now(),
            created_ms: bridge_core::protocol::now_ms(),
        });
        self.retarget(&inner);
        Ok(qr)
    }

    pub fn cancel_pairing(&self) {
        let mut inner = self.lock();
        inner.pending = None;
        self.retarget(&inner);
    }

    /// Completes pairing after the router verified the proof. Returns the session's phone name.
    pub fn complete_pairing(&self, phone_pub: [u8; 32], phone_name: String) -> Result<(), String> {
        let mut inner = self.lock();
        let pending = inner.pending.take().ok_or("No pairing in progress")?;
        if pending.created.elapsed() > PAIRING_TTL {
            self.retarget(&inner);
            return Err("Pairing code expired".into());
        }
        let key = SessionKey::derive(&pending.mac_secret, &phone_pub, &pending.token).map_err(|e| e.to_string())?;
        let pairing = Pairing {
            pid: pending.pid,
            mac_secret: pending.mac_secret,
            phone_pub,
            token: pending.token,
            relay_url: pending.relay_url,
            phone_name,
        };
        store::save(&pairing)?;
        inner.active = Some(Active { pairing, key });
        self.retarget(&inner);
        Ok(())
    }

    /// Token of the pairing in progress, if it is still valid.
    pub fn pending_token(&self) -> Option<[u8; 32]> {
        let inner = self.lock();
        inner.pending.as_ref().filter(|p| p.created.elapsed() <= PAIRING_TTL).map(|p| p.token)
    }

    pub fn unpair(&self) -> Result<(), String> {
        store::clear()?;
        let mut inner = self.lock();
        inner.active = None;
        inner.pending = None;
        inner.messages.clear();
        inner.latest_otp = None;
        inner.call = None;
        inner.links.clear();
        inner.relay_phone_seen = None;
        inner.unacked.clear();
        self.retarget(&inner);
        Ok(())
    }

    // ---- transports ----

    /// Registers an open direct link (Wi-Fi, USB or Bluetooth). A newer connection replaces an older
    /// one (dropping its sender ends the older connection's task). Anything the phone has not
    /// acknowledged yet goes out again on the new link at once.
    pub fn set_link(&self, transport: Transport, conn_id: u64, tx: mpsc::Sender<Vec<u8>>) {
        let mut inner = self.lock();
        for frame in inner.unacked.all(Instant::now()) {
            let _ = tx.try_send(frame);
        }
        inner.links.insert(transport, (conn_id, tx));
    }

    pub fn clear_link(&self, transport: Transport, conn_id: u64) {
        let mut inner = self.lock();
        if inner.links.get(&transport).is_some_and(|(id, _)| *id == conn_id) {
            inner.links.remove(&transport);
        }
    }

    pub fn set_relay(&self, tx: Option<mpsc::Sender<Vec<u8>>>) {
        let mut inner = self.lock();
        inner.relay = tx;
        if inner.relay.is_none() {
            inner.relay_phone_seen = None;
        }
    }

    /// Notes that the phone was heard from. On the relay that is the only sign the phone is
    /// there, so a phone coming back over the relay also gets the unacknowledged messages again.
    pub fn note_frame(&self, transport: Transport) {
        if transport == Transport::Relay {
            let mut inner = self.lock();
            let was_online = relay_phone_online(&inner);
            let now = Instant::now();
            inner.relay_phone_seen = Some(now);
            if !was_online {
                let frames = inner.unacked.all(now);
                if let Some(tx) = inner.relay.as_ref() {
                    for frame in frames {
                        let _ = tx.try_send(frame);
                    }
                }
            }
        }
    }

    /// The phone confirmed a message.
    pub fn ack(&self, id: &str) {
        self.lock().unacked.ack(id);
    }

    /// Sends again whatever has waited too long for an acknowledgement.
    pub fn resend_due(&self, now: Instant) {
        let mode = self.mode();
        let mut inner = self.lock();
        for frame in inner.unacked.due(now) {
            send_frame(&inner, mode, frame);
        }
    }

    /// Takes the messages that were never acknowledged in time.
    pub fn expire_unacked(&self, now: Instant) -> Vec<Pending> {
        self.lock().unacked.expire(now)
    }

    // ---- crypto ----

    pub fn open(&self, sealed: &[u8]) -> Option<Envelope> {
        let inner = self.lock();
        let active = inner.active.as_ref()?;
        let plaintext = active.key.open(sealed, &crypto::aad(&active.pairing.pid)).ok()?;
        serde_json::from_slice(&plaintext).ok()
    }

    /// Records a message id; returns false if it was already seen (replay or LAN+relay duplicate).
    pub fn first_sighting(&self, id: &str) -> bool {
        let mut inner = self.lock();
        if !inner.seen_set.insert(id.to_owned()) {
            return false;
        }
        inner.seen.push_back(id.to_owned());
        if inner.seen.len() > MAX_SEEN_IDS {
            if let Some(old) = inner.seen.pop_front() {
                inner.seen_set.remove(&old);
            }
        }
        true
    }

    /// Encrypts an envelope for the paired phone without sending it, for a link that must
    /// probe itself (Bluetooth keep-alive). `None` when no phone is paired.
    pub fn seal(&self, envelope: &Envelope) -> Option<Vec<u8>> {
        let inner = self.lock();
        let active = inner.active.as_ref()?;
        let json = serde_json::to_vec(envelope).ok()?;
        Some(Frame::Sealed(active.key.seal(&json, &crypto::aad(&active.pairing.pid))).encode())
    }

    /// Encrypts and sends over the selected link, then the other open links, then the relay.
    /// Messages that need an acknowledgement are also kept and sent again until the phone confirms.
    pub fn send(&self, envelope: &Envelope) -> Result<(), String> {
        let mode = self.mode();
        let mut inner = self.lock();
        let active = inner.active.as_ref().ok_or("No phone is paired.")?;
        let json = serde_json::to_vec(envelope).map_err(|e| e.to_string())?;
        let frame = Frame::Sealed(active.key.seal(&json, &crypto::aad(&active.pairing.pid))).encode();
        if !send_frame(&inner, mode, frame.clone()) {
            return Err("Phone is offline. Check that SMS Bridge is running on it.".into());
        }
        if envelope.payload.needs_ack() {
            let request_id = match &envelope.payload {
                Payload::SendSms { request_id, .. } => Some(request_id.clone()),
                _ => None,
            };
            let now = Instant::now();
            inner.unacked.track(Pending { id: envelope.id.clone(), frame, request_id, created: now, last_sent: now });
        }
        Ok(())
    }

    // ---- messages ----

    pub fn push_message(&self, message: UiMessage) {
        let mut inner = self.lock();
        if message.otp.is_some() {
            inner.latest_otp = message.otp.clone();
        }
        inner.messages.push_back(message);
        while inner.messages.len() > MAX_MESSAGES {
            inner.messages.pop_front();
        }
    }

    pub fn set_message_status(&self, request_id: &str, status: &str) -> Option<UiMessage> {
        let mut inner = self.lock();
        let msg = inner.messages.iter_mut().rev().find(|m| m.id == request_id)?;
        msg.status = Some(status.to_owned());
        Some(msg.clone())
    }

    pub fn messages(&self) -> Vec<UiMessage> {
        self.lock().messages.iter().cloned().collect()
    }

    pub fn otp_for(&self, message_id: &str) -> Option<String> {
        self.lock().messages.iter().find(|m| m.id == message_id).and_then(|m| m.otp.clone())
    }

    /// Stores the phone's latest call state. Returns true when a ringing call is new (notify once).
    pub fn set_call(&self, call: UiCall) -> bool {
        let mut inner = self.lock();
        let fresh_ring = call.phase == bridge_core::protocol::CallPhase::Ringing
            && inner.call.as_ref().is_none_or(|c| c.call_id != call.call_id);
        inner.call = Some(call);
        fresh_ring
    }

    pub fn current_call(&self) -> Option<UiCall> {
        self.lock().call.clone()
    }

    pub fn latest_otp(&self) -> Option<String> {
        self.lock().latest_otp.clone()
    }

    pub fn status(&self) -> Status {
        let mode = self.mode();
        let mut inner = self.lock();
        let link = preference_order(mode)
            .into_iter()
            .find(|t| {
                if *t == Transport::Relay {
                    inner.relay.is_some() && relay_phone_online(&inner)
                } else {
                    inner.links.get(t).is_some_and(|(_, tx)| !tx.is_closed())
                }
            })
            .map_or("offline", Transport::as_str);
        let paired = inner.active.is_some();
        let pending = inner.pending.as_ref().filter(|p| p.created.elapsed() <= PAIRING_TTL);
        let code_shown = pending.is_some();
        let pairing_expires_ms = pending.map(|p| p.created_ms + PAIRING_TTL.as_millis() as i64);
        let phone_reached_us = inner.links.values().any(|(_, tx)| !tx.is_closed());
        let link = if paired { link } else { "offline" };
        let since_ms = if paired {
            let now = bridge_core::protocol::now_ms();
            let since = match inner.shown_link {
                Some((shown, at)) if shown == link => at,
                _ => now,
            };
            inner.shown_link = Some((link, since));
            Some(since)
        } else {
            inner.shown_link = None;
            None
        };
        Status {
            paired,
            pairing: code_shown,
            phone_name: inner.active.as_ref().map(|a| a.pairing.phone_name.clone()),
            link,
            mode: mode.as_str(),
            hint: inner.hints.get(&mode).cloned(),
            relay_url: inner.active.as_ref().map(|a| a.pairing.relay_url.clone()).filter(|u| !u.is_empty()),
            phase: phase_of(paired, code_shown, phone_reached_us, link),
            since_ms,
            pairing_expires_ms,
        }
    }
}

/// The relay is never a user choice; treat a stored "relay" as the default.
fn selectable(mode: LinkMode) -> LinkMode {
    if mode == LinkMode::Relay { LinkMode::default() } else { mode }
}

/// Hands a sealed frame to the best open link. False if none took it.
fn send_frame(inner: &Inner, mode: LinkMode, frame: Vec<u8>) -> bool {
    for transport in preference_order(mode) {
        let tx = if transport == Transport::Relay {
            inner.relay.as_ref().filter(|_| relay_phone_online(inner))
        } else {
            inner.links.get(&transport).map(|(_, tx)| tx).filter(|tx| !tx.is_closed())
        };
        if let Some(tx) = tx {
            if tx.try_send(frame.clone()).is_ok() {
                return true;
            }
        }
    }
    false
}

fn relay_phone_online(inner: &Inner) -> bool {
    inner.relay_phone_seen.is_some_and(|t| t.elapsed() < RELAY_PHONE_TIMEOUT)
}

fn target_of(inner: &Inner) -> Option<Target> {
    if let Some(active) = &inner.active {
        return Some(Target {
            pid: active.pairing.pid.clone(),
            lan_tag: crypto::lan_tag(&active.pairing.token),
            ble_tag: crypto::ble_tag(&active.pairing.token),
            relay_url: active.pairing.relay_url.clone(),
        });
    }
    inner.pending.as_ref().map(|p| Target {
        pid: p.pid.clone(),
        lan_tag: crypto::lan_tag(&p.token),
        ble_tag: crypto::ble_tag(&p.token),
        relay_url: p.relay_url.clone(),
    })
}

pub fn mac_name() -> String {
    let raw = gethostname::gethostname().to_string_lossy().into_owned();
    let name = raw.trim_end_matches(".local").trim();
    if name.is_empty() { "Mac".into() } else { name.chars().take(40).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paired_state(mode: LinkMode) -> AppState {
        let pairing = Pairing {
            pid: "pid".into(),
            mac_secret: [1; 32],
            phone_pub: crypto::public_from_secret(&[2; 32]),
            token: [3; 32],
            relay_url: String::new(),
            phone_name: "Phone".into(),
        };
        let key = SessionKey::derive(&pairing.mac_secret, &pairing.phone_pub, &pairing.token).unwrap();
        AppState::from_parts(Some(Active { pairing, key }), mode)
    }

    fn open(state: &AppState, t: Transport, id: u64) -> mpsc::Receiver<Vec<u8>> {
        let (tx, rx) = mpsc::channel(4);
        state.set_link(t, id, tx);
        rx
    }

    #[test]
    fn selected_link_is_tried_first_then_the_rest() {
        use Transport::*;
        assert_eq!(preference_order(LinkMode::Usb), vec![Usb, Wifi, Bluetooth, Relay]);
        assert_eq!(preference_order(LinkMode::Bluetooth), vec![Bluetooth, Wifi, Usb, Relay]);
        assert_eq!(preference_order(LinkMode::Wifi), vec![Wifi, Usb, Bluetooth, Relay]);
    }

    #[test]
    fn send_uses_the_selected_link_when_several_are_open() {
        let state = paired_state(LinkMode::Usb);
        let mut wifi = open(&state, Transport::Wifi, 1);
        let mut usb = open(&state, Transport::Usb, 2);
        state.send(&Envelope::new(bridge_core::protocol::Payload::Ping)).unwrap();
        assert!(usb.try_recv().is_ok());
        assert!(wifi.try_recv().is_err());
        assert_eq!(state.status().link, "usb");
    }

    #[test]
    fn send_falls_back_when_the_selected_link_is_down() {
        let state = paired_state(LinkMode::Bluetooth);
        let mut wifi = open(&state, Transport::Wifi, 1);
        state.send(&Envelope::new(bridge_core::protocol::Payload::Ping)).unwrap();
        assert!(wifi.try_recv().is_ok());
        assert_eq!(state.status().link, "wifi");
        assert_eq!(state.status().mode, "bluetooth");
    }

    #[test]
    fn send_fails_when_nothing_is_connected() {
        let state = paired_state(LinkMode::Wifi);
        assert!(state.send(&Envelope::new(bridge_core::protocol::Payload::Ping)).is_err());
        assert_eq!(state.status().link, "offline");
    }

    #[test]
    fn clear_link_only_removes_its_own_connection() {
        let state = paired_state(LinkMode::Wifi);
        let _rx = open(&state, Transport::Wifi, 5);
        state.clear_link(Transport::Wifi, 4); // an older connection closing late
        assert_eq!(state.status().link, "wifi");
        state.clear_link(Transport::Wifi, 5);
        assert_eq!(state.status().link, "offline");
    }

    fn send_sms() -> Envelope {
        Envelope::new(Payload::SendSms { request_id: "r1".into(), address: "+998XXXXXXXXX".into(), body: "hi".into() })
    }

    #[test]
    fn unacknowledged_sms_goes_out_again_on_the_next_link() {
        let state = paired_state(LinkMode::Wifi);
        let mut first = open(&state, Transport::Wifi, 1);
        let env = send_sms();
        state.send(&env).unwrap();
        assert!(first.try_recv().is_ok());
        // The link dies before the phone confirms; the phone reconnects.
        state.clear_link(Transport::Wifi, 1);
        let mut second = open(&state, Transport::Wifi, 2);
        assert!(second.try_recv().is_ok(), "resent on the new link");
        // Once acknowledged, it is not sent again.
        state.ack(&env.id);
        let mut third = open(&state, Transport::Wifi, 3);
        assert!(third.try_recv().is_err());
    }

    #[test]
    fn pings_are_not_kept_for_resending() {
        let state = paired_state(LinkMode::Wifi);
        let _first = open(&state, Transport::Wifi, 1);
        state.send(&Envelope::new(Payload::Ping)).unwrap();
        let mut second = open(&state, Transport::Wifi, 2);
        assert!(second.try_recv().is_err());
    }

    #[test]
    fn offline_send_fails_at_once_and_is_not_queued() {
        let state = paired_state(LinkMode::Wifi);
        assert!(state.send(&send_sms()).is_err());
        let mut link = open(&state, Transport::Wifi, 1);
        assert!(link.try_recv().is_err());
    }

    #[test]
    fn unanswered_sms_is_given_up_with_its_request_id() {
        let state = paired_state(LinkMode::Wifi);
        let _link = open(&state, Transport::Wifi, 1);
        state.send(&send_sms()).unwrap();
        let gone = state.expire_unacked(Instant::now() + crate::delivery::GIVE_UP_AFTER);
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].request_id.as_deref(), Some("r1"));
    }

    #[test]
    fn seal_needs_a_pairing_and_does_not_queue() {
        let unpaired = AppState::from_parts(None, LinkMode::Wifi);
        assert!(unpaired.seal(&Envelope::new(Payload::Ping)).is_none());
        let state = paired_state(LinkMode::Bluetooth);
        let frame = state.seal(&Envelope::new(Payload::Ping)).expect("sealed");
        assert!(matches!(Frame::decode(&frame), Ok(Frame::Sealed(_))));
        let mut rx = open(&state, Transport::Bluetooth, 1);
        assert!(rx.try_recv().is_err(), "sealing sends nothing");
    }

    #[test]
    fn phases_follow_pairing_and_link() {
        assert_eq!(phase_of(false, false, false, "offline"), "unpaired");
        assert_eq!(phase_of(false, true, false, "offline"), "waiting_for_scan");
        assert_eq!(phase_of(false, true, true, "offline"), "pairing");
        assert_eq!(phase_of(true, false, false, "offline"), "connecting");
        assert_eq!(phase_of(true, false, true, "wifi"), "connected");
    }

    #[test]
    fn status_reports_phase_and_keeps_since_until_the_link_changes() {
        let state = paired_state(LinkMode::Wifi);
        let offline = state.status();
        assert_eq!(offline.phase, "connecting");
        let first = offline.since_ms.unwrap();
        assert_eq!(state.status().since_ms, Some(first), "unchanged while still offline");
        let _rx = open(&state, Transport::Wifi, 1);
        let online = state.status();
        assert_eq!(online.phase, "connected");
        assert!(online.since_ms.unwrap() >= first);
        assert_eq!(online.pairing_expires_ms, None);
    }

    #[test]
    fn pairing_code_reports_expiry_and_when_the_phone_arrives() {
        let state = AppState::from_parts(None, LinkMode::Wifi);
        assert_eq!(state.status().phase, "unpaired");
        state.begin_pairing(String::new()).unwrap();
        let waiting = state.status();
        assert_eq!(waiting.phase, "waiting_for_scan");
        let expires = waiting.pairing_expires_ms.unwrap();
        let now = bridge_core::protocol::now_ms();
        assert!(expires > now && expires <= now + PAIRING_TTL.as_millis() as i64);
        assert_eq!(waiting.since_ms, None);
        let _rx = open(&state, Transport::Usb, 1);
        assert_eq!(state.status().phase, "pairing");
    }

    #[test]
    fn relay_cannot_be_selected_and_a_stored_relay_becomes_wifi() {
        let state = paired_state(LinkMode::Relay);
        assert_eq!(state.mode(), LinkMode::Wifi);
        assert!(state.set_mode(LinkMode::Relay).is_err());
    }

    #[test]
    fn hints_report_changes() {
        let state = paired_state(LinkMode::Usb);
        assert!(state.set_hint(LinkMode::Usb, Some("no adb".into())));
        assert!(!state.set_hint(LinkMode::Usb, Some("no adb".into())));
        assert_eq!(state.status().hint.as_deref(), Some("no adb"));
        assert!(state.set_hint(LinkMode::Usb, None));
        assert!(!state.set_hint(LinkMode::Usb, None));
        assert_eq!(state.status().hint, None);
    }
}
