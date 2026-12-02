//! USB link: the phone reaches the Mac's local server through `adb reverse`.
//!
//! While USB is the selected link, this task finds `adb`, looks for phones with USB debugging
//! allowed, and sets up `adb reverse tcp:48484 tcp:48484` for each one, again every few seconds
//! because the forward is lost when the cable is unplugged. It only ever runs fixed arguments
//! (no shell) and checks each device serial before passing it to adb.

use crate::router;
use crate::state::AppState;
use bridge_core::link::LinkMode;
use bridge_core::protocol::DEFAULT_LAN_PORT;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tauri::AppHandle;
use tokio::process::Command;

const POLL: Duration = Duration::from_secs(4);
const ADB_TIMEOUT: Duration = Duration::from_secs(8);

const NO_ADB: &str = "USB needs Android platform-tools (adb). Install it with: brew install --cask android-platform-tools";
const NO_PHONE: &str = "No phone found. Plug it in and allow USB debugging on the phone.";

#[derive(Debug, PartialEq, Eq)]
pub struct AdbDevice {
    pub serial: String,
    pub state: String,
}

/// Parses `adb devices` output. Only the first two columns matter.
pub fn parse_devices(output: &str) -> Vec<AdbDevice> {
    output
        .lines()
        .skip_while(|l| !l.starts_with("List of devices"))
        .skip(1)
        .filter_map(|line| {
            let mut cols = line.split_whitespace();
            Some(AdbDevice { serial: cols.next()?.to_owned(), state: cols.next()?.to_owned() })
        })
        .collect()
}

/// A serial goes to adb as an argument, so refuse anything that could be read as an option.
pub fn is_safe_serial(serial: &str) -> bool {
    !serial.is_empty()
        && serial.len() <= 64
        && !serial.starts_with('-')
        && serial.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-'))
}

/// What to tell the user given the devices adb listed.
pub fn hint_for(devices: &[AdbDevice]) -> Option<String> {
    if devices.iter().any(|d| d.state == "device") {
        return None;
    }
    if devices.iter().any(|d| d.state == "unauthorized") {
        return Some("Allow USB debugging on the phone (tap “Allow” on the prompt).".into());
    }
    Some(NO_PHONE.into())
}

fn adb_candidates() -> Vec<PathBuf> {
    let mut paths = vec![PathBuf::from("/opt/homebrew/bin/adb"), PathBuf::from("/usr/local/bin/adb")];
    if let Some(home) = std::env::var_os("HOME") {
        paths.push(PathBuf::from(home).join("Library/Android/sdk/platform-tools/adb"));
    }
    paths
}

fn find_adb() -> Option<PathBuf> {
    adb_candidates().into_iter().find(|p| p.is_file())
}

async fn adb(adb: &PathBuf, args: &[&str]) -> Option<String> {
    let run = Command::new(adb).args(args).kill_on_drop(true).output();
    let out = tokio::time::timeout(ADB_TIMEOUT, run).await.ok()?.ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Sets up the forward for every authorised phone. Returns the hint to show, if any.
async fn sync(adb_path: &PathBuf) -> Option<String> {
    let Some(listing) = adb(adb_path, &["devices"]).await else {
        return Some("adb didn't answer. Unplug and replug the phone, or run “adb kill-server”.".into());
    };
    let devices = parse_devices(&listing);
    let port = format!("tcp:{DEFAULT_LAN_PORT}");
    for device in devices.iter().filter(|d| d.state == "device" && is_safe_serial(&d.serial)) {
        if adb(adb_path, &["-s", &device.serial, "reverse", &port, &port]).await.is_none() {
            return Some("Couldn't set up the USB forward. Replug the phone.".into());
        }
    }
    hint_for(&devices)
}

pub async fn run(app: AppHandle, state: Arc<AppState>) {
    let mut mode = state.subscribe_mode();
    loop {
        if *mode.borrow_and_update() == LinkMode::Usb {
            let hint = match find_adb() {
                Some(path) => sync(&path).await,
                None => Some(NO_ADB.into()),
            };
            if state.set_hint(LinkMode::Usb, hint.clone()) || hint.is_none() {
                router::emit_status(&app, &state);
            }
            tokio::select! {
                _ = tokio::time::sleep(POLL) => {}
                changed = mode.changed() => if changed.is_err() { return },
            }
        } else {
            state.set_hint(LinkMode::Usb, None);
            if mode.changed().await.is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTING: &str = "List of devices attached\nR58M123ABC\tdevice\nemulator-5554\tunauthorized\n192.168.1.9:5555\toffline\n\n";

    #[test]
    fn parses_adb_listing() {
        let devices = parse_devices(LISTING);
        assert_eq!(devices.len(), 3);
        assert_eq!(devices[0], AdbDevice { serial: "R58M123ABC".into(), state: "device".into() });
        assert_eq!(devices[1].state, "unauthorized");
    }

    #[test]
    fn ignores_daemon_noise_before_the_header() {
        let out = "* daemon not running; starting now at tcp:5037\n* daemon started successfully\nList of devices attached\n\n";
        assert!(parse_devices(out).is_empty());
    }

    #[test]
    fn serial_checks_block_option_injection() {
        assert!(is_safe_serial("R58M123ABC"));
        assert!(is_safe_serial("192.168.1.9:5555"));
        assert!(!is_safe_serial("-s"));
        assert!(!is_safe_serial("a b"));
        assert!(!is_safe_serial("a;rm"));
        assert!(!is_safe_serial(""));
    }

    #[test]
    fn hints_follow_device_state() {
        assert_eq!(hint_for(&parse_devices(LISTING)), None);
        assert!(hint_for(&[]).unwrap().contains("No phone"));
        let unauth = parse_devices("List of devices attached\nX\tunauthorized\n");
        assert!(hint_for(&unauth).unwrap().contains("Allow USB debugging"));
    }
}
