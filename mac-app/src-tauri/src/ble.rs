//! Bluetooth LE link, Mac side. The Mac is the central: it scans for the phone's service,
//! connects, reads the tag to be sure it is its own phone, subscribes to notifications and
//! exchanges frames in chunks (see `bridge_core::link`).
//!
//! Runs only while Bluetooth is the selected link. Frames are end-to-end encrypted, so the
//! tag check is about not wasting a connection on someone else's device, not about secrecy.

use crate::router;
use crate::state::{AppState, Target, Transport};
use bridge_core::link::{
    split, Reassembler, LinkMode, BLE_RX_CHAR_UUID, BLE_SERVICE_UUID, BLE_TAG_CHAR_UUID, BLE_TX_CHAR_UUID,
};
use bridge_core::protocol::{Envelope, Payload};
use btleplug::api::{Central, Characteristic, Manager as _, Peripheral as _, ScanFilter, WriteType};
use btleplug::platform::{Adapter, Manager, Peripheral};
use futures_util::StreamExt;
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::AppHandle;
use tokio::sync::mpsc;
use uuid::Uuid;

/// Bytes per write to the phone, header included. Safe for the ATT size macOS negotiates
/// (typically 185 or more); the phone refuses long (prepared) writes.
const WRITE_CHUNK: usize = 180;
const SCAN_WINDOW: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const RETRY_DELAY: Duration = Duration::from_secs(3);
const LIVENESS_CHECK: Duration = Duration::from_secs(5);
/// The Mac pings the phone this often. The phone answers, so silence means the phone's side is
/// gone even when macOS still reports the radio link as connected (the app was restarted or
/// killed while Android kept the Bluetooth connection up).
const PING_INTERVAL: Duration = Duration::from_secs(10);
/// No frame from the phone for this long ends the session; the same limit as Wi-Fi and USB.
const IDLE_TIMEOUT: Duration = Duration::from_secs(35);

static NEXT_CONN_ID: AtomicU64 = AtomicU64::new(1 << 32);

fn uuid(s: &str) -> Uuid {
    Uuid::parse_str(s).expect("valid UUID constant")
}

/// Compares in constant time; both tags are short and secret-derived.
pub fn tags_match(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Why a phone that advertises our service was not used. Later variants are more telling,
/// so the largest one seen in a scan round is the one shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Failure {
    /// Could not connect, discover services or read the tag (often temporary).
    Connect,
    /// Connected, but the phone has no tag characteristic: a different app version.
    NoTag,
    /// Connected and read the tag, but it is not ours: the phone is paired with another Mac.
    Mismatch,
}

/// What one scan round found.
struct Scan {
    found: Option<Peripheral>,
    saw_phone: bool,
    failure: Option<Failure>,
}

/// The hint to show after a scan round that did not end in a connection.
fn scan_hint(saw_phone: bool, failure: Option<Failure>) -> &'static str {
    match failure {
        Some(Failure::Mismatch) => {
            "Found a phone over Bluetooth, but it is paired with a different Mac. Unpair on both and pair again."
        }
        Some(Failure::NoTag) => {
            "Found the phone, but its SMS Bridge app is a different version. Install the matching app on the phone."
        }
        Some(Failure::Connect) => {
            "Found the phone but could not connect. Turn Bluetooth off and on on the phone and wait a few seconds."
        }
        None if saw_phone => "Found the phone, connecting…",
        None => {
            "No phone found over Bluetooth yet. On the phone pick Bluetooth and keep SMS Bridge open. \
             If this stays, check System Settings > Privacy & Security > Bluetooth."
        }
    }
}

fn set_hint(app: &AppHandle, state: &Arc<AppState>, hint: Option<&str>) {
    if state.set_hint(LinkMode::Bluetooth, hint.map(str::to_owned)) {
        router::emit_status(app, state);
    }
}

pub async fn run(app: AppHandle, state: Arc<AppState>) {
    let mut mode = state.subscribe_mode();
    let mut targets = state.subscribe_target();
    // Created on first use: creating it is what makes macOS ask for Bluetooth permission.
    let mut manager: Option<Manager> = None;
    // What the last scan round found, so the hint does not flip back to "Looking…" every retry.
    let mut last_hint: Option<&'static str> = None;
    loop {
        if *mode.borrow_and_update() != LinkMode::Bluetooth {
            last_hint = None;
            set_hint(&app, &state, None);
            if mode.changed().await.is_err() {
                return;
            }
            continue;
        }
        let target = targets.borrow_and_update().clone();
        let Some(target) = target else {
            set_hint(&app, &state, Some("Pair with your phone first."));
            tokio::select! {
                changed = targets.changed() => if changed.is_err() { return },
                changed = mode.changed() => if changed.is_err() { return },
            }
            continue;
        };
        if manager.is_none() {
            match Manager::new().await {
                Ok(m) => manager = Some(m),
                Err(e) => {
                    tracing::warn!(error = %e, "Bluetooth unavailable");
                    set_hint(&app, &state, Some("Bluetooth isn't available. Allow SMS Bridge in System Settings > Privacy & Security > Bluetooth."));
                    if mode.changed().await.is_err() {
                        return;
                    }
                    continue;
                }
            }
        }
        if let Some(m) = manager.as_ref() {
            session(&app, &state, m, &target, &mut mode, &mut targets, &mut last_hint).await;
        }
        tokio::select! {
            _ = tokio::time::sleep(RETRY_DELAY) => {}
            changed = mode.changed() => if changed.is_err() { return },
        }
    }
}

async fn first_adapter(manager: &Manager) -> Option<Adapter> {
    manager.adapters().await.ok()?.into_iter().next()
}

/// One scan-connect-serve cycle; the caller waits briefly before the next one.
async fn session(
    app: &AppHandle,
    state: &Arc<AppState>,
    manager: &Manager,
    target: &Target,
    mode: &mut tokio::sync::watch::Receiver<LinkMode>,
    targets: &mut tokio::sync::watch::Receiver<Option<Target>>,
    last_hint: &mut Option<&'static str>,
) {
    let Some(adapter) = first_adapter(manager).await else {
        set_hint(app, state, Some("Turn Bluetooth on in the Mac's menu bar."));
        return;
    };
    set_hint(
        app,
        state,
        Some(last_hint.unwrap_or("Looking for your phone over Bluetooth. Keep SMS Bridge open on the phone.")),
    );
    if let Err(e) = adapter.start_scan(ScanFilter { services: vec![uuid(BLE_SERVICE_UUID)] }).await {
        tracing::warn!(error = %e, "Bluetooth scan failed");
        set_hint(app, state, Some("Bluetooth scan failed. Check that Bluetooth is on."));
        return;
    }
    let scan = find_own_phone(&adapter, &target.ble_tag, mode).await;
    let _ = adapter.stop_scan().await;
    let Some(peripheral) = scan.found else {
        if *mode.borrow() == LinkMode::Bluetooth {
            tracing::info!(saw_phone = scan.saw_phone, failure = ?scan.failure, "no Bluetooth phone this round");
            let hint = scan_hint(scan.saw_phone, scan.failure);
            *last_hint = Some(hint);
            set_hint(app, state, Some(hint));
        }
        return;
    };
    *last_hint = None;
    set_hint(app, state, None);
    serve(app, state, peripheral, mode, targets).await;
}

/// Scans for up to [`SCAN_WINDOW`]. A phone whose tag matches comes back connected; every other
/// outcome is described in [`Scan`] so the user can be told what is wrong.
async fn find_own_phone(
    adapter: &Adapter,
    tag: &[u8; 12],
    mode: &mut tokio::sync::watch::Receiver<LinkMode>,
) -> Scan {
    let service = uuid(BLE_SERVICE_UUID);
    let mut scan = Scan { found: None, saw_phone: false, failure: None };
    let mut rejected = HashSet::new();
    let deadline = Instant::now() + SCAN_WINDOW;
    while Instant::now() < deadline {
        if *mode.borrow() != LinkMode::Bluetooth {
            return scan;
        }
        let Ok(peripherals) = adapter.peripherals().await else { return scan };
        for p in peripherals {
            let id = p.id();
            if rejected.contains(&id) {
                continue;
            }
            let advertises = p.properties().await.ok().flatten().is_some_and(|props| props.services.contains(&service));
            if !advertises {
                continue;
            }
            scan.saw_phone = true;
            let failure = match tokio::time::timeout(CONNECT_TIMEOUT, check_tag(&p, tag)).await {
                Ok(Ok(())) => {
                    scan.found = Some(p);
                    return scan;
                }
                Ok(Err(failure)) => failure,
                Err(_) => Failure::Connect,
            };
            scan.failure = scan.failure.max(Some(failure));
            // A wrong tag or app version will not fix itself this round; a failed connection might.
            if failure != Failure::Connect {
                rejected.insert(id);
            }
            let _ = p.disconnect().await;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    scan
}

/// Connects, discovers services and compares the phone's tag with ours.
async fn check_tag(p: &Peripheral, expected: &[u8; 12]) -> Result<(), Failure> {
    if p.connect().await.is_err() || p.discover_services().await.is_err() {
        return Err(Failure::Connect);
    }
    let tag_uuid = uuid(BLE_TAG_CHAR_UUID);
    let tags: Vec<_> = p.characteristics().into_iter().filter(|c| c.uuid == tag_uuid).collect();
    tag_count_ok(tags.len())?;
    let c = &tags[0];
    match p.read(c).await {
        Ok(tag) if tags_match(&tag, expected) => Ok(()),
        Ok(_) => Err(Failure::Mismatch),
        Err(_) => Err(Failure::Connect),
    }
}

/// Exactly one tag is expected. Two mean the phone is still replacing an older Bluetooth
/// session (for example right after re-pairing): reading would pick either one, so treat it as
/// a temporary connection failure and try again shortly instead of calling it a mismatch.
/// Writes one frame in chunks. False when the phone refused a write: the link is gone.
async fn write_frame(p: &Peripheral, rx: &Characteristic, frame: &[u8]) -> bool {
    let Ok(chunks) = split(frame, WRITE_CHUNK) else { return true };
    for chunk in chunks {
        if p.write(rx, &chunk, WriteType::WithResponse).await.is_err() {
            return false;
        }
    }
    true
}

fn idle_too_long(silent_for: Duration) -> bool {
    silent_for > IDLE_TIMEOUT
}

fn tag_count_ok(count: usize) -> Result<(), Failure> {
    match count {
        0 => Err(Failure::NoTag),
        1 => Ok(()),
        _ => Err(Failure::Connect),
    }
}

/// Moves frames both ways until the phone disconnects, the link is deselected or pairing changes.
async fn serve(
    app: &AppHandle,
    state: &Arc<AppState>,
    p: Peripheral,
    mode: &mut tokio::sync::watch::Receiver<LinkMode>,
    targets: &mut tokio::sync::watch::Receiver<Option<Target>>,
) {
    let (rx_uuid, tx_uuid) = (uuid(BLE_RX_CHAR_UUID), uuid(BLE_TX_CHAR_UUID));
    let chars = p.characteristics();
    let (Some(rx), Some(tx)) = (
        chars.iter().find(|c| c.uuid == rx_uuid).cloned(),
        chars.iter().find(|c| c.uuid == tx_uuid).cloned(),
    ) else {
        let _ = p.disconnect().await;
        return;
    };
    if p.subscribe(&tx).await.is_err() {
        let _ = p.disconnect().await;
        return;
    }
    let Ok(mut notifications) = p.notifications().await else {
        let _ = p.disconnect().await;
        return;
    };

    let conn_id = NEXT_CONN_ID.fetch_add(1, Ordering::Relaxed);
    let (out_tx, mut out_rx) = mpsc::channel::<Vec<u8>>(64);
    state.set_link(Transport::Bluetooth, conn_id, out_tx);
    tracing::info!(conn_id, "phone connected over Bluetooth");
    router::emit_status(app, state);

    let mut reassembler = Reassembler::default();
    let mut liveness = tokio::time::interval(LIVENESS_CHECK);
    let mut ping = tokio::time::interval(PING_INTERVAL);
    ping.reset(); // the first ping after one interval, not at once
    let mut last_seen = Instant::now();
    loop {
        tokio::select! {
            note = notifications.next() => match note {
                Some(n) if n.uuid == tx_uuid => {
                    last_seen = Instant::now();
                    match reassembler.push(&n.value) {
                        Ok(Some(frame)) => router::handle_frame(app, state, &frame, Transport::Bluetooth),
                        Ok(None) => {}
                        Err(e) => tracing::debug!(error = %e, "dropping bad Bluetooth chunk"),
                    }
                }
                Some(_) => {}
                None => break,
            },
            frame = out_rx.recv() => {
                let Some(frame) = frame else { break };
                if !write_frame(&p, &rx, &frame).await { break }
            }
            _ = ping.tick() => {
                if idle_too_long(last_seen.elapsed()) {
                    tracing::info!(conn_id, "phone stopped answering over Bluetooth");
                    break;
                }
                // A write to a phone whose Bluetooth service is gone fails at once. While pairing
                // there is no key yet; the idle limit still applies then.
                if let Some(frame) = state.seal(&Envelope::new(Payload::Ping)) {
                    if !write_frame(&p, &rx, &frame).await { break }
                }
            }
            _ = liveness.tick() => if !p.is_connected().await.unwrap_or(false) { break },
            changed = mode.changed() => { if changed.is_err() || *mode.borrow() != LinkMode::Bluetooth { break } }
            changed = targets.changed() => { let _ = changed; break }
        }
    }
    state.clear_link(Transport::Bluetooth, conn_id);
    let _ = p.disconnect().await;
    tracing::info!(conn_id, "Bluetooth link closed");
    router::emit_status(app, state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worst_failure_wins() {
        assert!(Failure::Mismatch > Failure::NoTag && Failure::NoTag > Failure::Connect);
        assert_eq!(Some(Failure::Connect).max(Some(Failure::Mismatch)), Some(Failure::Mismatch));
        assert_eq!(None.max(Some(Failure::Connect)), Some(Failure::Connect));
        assert_eq!(Some(Failure::NoTag).max(Some(Failure::Connect)), Some(Failure::NoTag));
    }

    #[test]
    fn each_outcome_has_its_own_hint() {
        let hints = [
            scan_hint(true, Some(Failure::Mismatch)),
            scan_hint(true, Some(Failure::NoTag)),
            scan_hint(true, Some(Failure::Connect)),
            scan_hint(true, None),
            scan_hint(false, None),
        ];
        for (i, a) in hints.iter().enumerate() {
            assert!(!a.is_empty());
            for b in &hints[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert!(scan_hint(true, Some(Failure::Mismatch)).contains("different Mac"));
        assert!(scan_hint(false, None).contains("Privacy & Security"));
    }

    #[test]
    fn a_silent_phone_is_dropped_after_three_missed_pings() {
        assert!(!idle_too_long(PING_INTERVAL * 3));
        assert!(idle_too_long(IDLE_TIMEOUT + Duration::from_millis(1)));
        assert!(IDLE_TIMEOUT > PING_INTERVAL * 3, "one late pong must not end the session");
    }

    #[test]
    fn duplicate_tags_are_retried_not_rejected() {
        assert_eq!(tag_count_ok(0), Err(Failure::NoTag));
        assert_eq!(tag_count_ok(1), Ok(()));
        assert_eq!(tag_count_ok(2), Err(Failure::Connect));
    }

    #[test]
    fn tag_comparison() {
        assert!(tags_match(&[1, 2, 3], &[1, 2, 3]));
        assert!(!tags_match(&[1, 2, 3], &[1, 2, 4]));
        assert!(!tags_match(&[1, 2, 3], &[1, 2]));
        assert!(tags_match(&[], &[]));
    }
}
