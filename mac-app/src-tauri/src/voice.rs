//! Call voice on the Mac.
//!
//! The Swift `voice-helper` (bundled next to the app binary) connects to the paired phone as a
//! Bluetooth hands-free device, like a car kit. Android then sends the call's voice to the Mac,
//! and the helper plays it on the Mac's speakers and sends the Mac's microphone back.
//!
//! This module starts the helper, restarts it if it stops, forwards checked commands and turns
//! its events into a `voice` event for the UI. The helper never reports phone numbers.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};

const RESTART_DELAY: Duration = Duration::from_secs(5);
const DEVICES_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_LINE: usize = 16 * 1024;
const MAX_ERROR_CHARS: usize = 300;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    #[default]
    Mac,
    Phone,
}

impl Route {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "mac" => Ok(Self::Mac),
            "phone" => Ok(Self::Phone),
            _ => Err("Choose Mac or phone.".into()),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Mac => "mac",
            Self::Phone => "phone",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceDevice {
    pub name: String,
    pub address: String,
    pub connected: bool,
}

/// One line from the helper.
#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum HelperEvent {
    State {
        link: String,
        #[serde(default)]
        device: Option<String>,
        sco: bool,
        call: String,
        audio: bool,
        prefer: Route,
    },
    Devices {
        devices: Vec<VoiceDevice>,
    },
    Error {
        message: String,
    },
}

/// What the UI draws. `address` is the saved phone (a Bluetooth address, not a phone number).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct VoiceStatus {
    pub available: bool,
    pub address: Option<String>,
    pub device: Option<String>,
    pub link: String,
    pub sco: bool,
    pub call: String,
    pub audio: bool,
    pub prefer: Route,
    pub error: Option<String>,
}

pub fn parse_event(line: &str) -> Option<HelperEvent> {
    if line.len() > MAX_LINE {
        return None;
    }
    serde_json::from_str(line).ok()
}

/// Accepts `aa:bb:..` or `aa-bb-..`, returns lower-case dash form.
pub fn validate_address(raw: &str) -> Result<String, String> {
    let parts: Vec<&str> = raw.trim().split(['-', ':']).collect();
    let ok = parts.len() == 6 && parts.iter().all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()));
    if !ok {
        return Err("That is not a Bluetooth device.".into());
    }
    Ok(parts.join("-").to_ascii_lowercase())
}

fn command(cmd: &str) -> String {
    serde_json::json!({ "cmd": cmd }).to_string()
}

fn connect_command(address: &str) -> String {
    serde_json::json!({ "cmd": "connect", "address": address }).to_string()
}

fn route_command(cmd: &str, route: Route) -> String {
    serde_json::json!({ "cmd": cmd, "to": route.as_str() }).to_string()
}

/// Applies a helper event to the status. Returns true if the UI should redraw.
pub fn apply(status: &mut VoiceStatus, event: &HelperEvent) -> bool {
    let before = status.clone();
    match event {
        HelperEvent::State { link, device, sco, call, audio, prefer } => {
            status.link = clip(link, 20);
            status.device = device.as_deref().map(|d| clip(d, 80));
            status.sco = *sco;
            status.call = clip(call, 20);
            status.audio = *audio;
            status.prefer = *prefer;
            if status.link == "connected" && (status.audio || !status.sco) && before.link != "connected" {
                status.error = None;
            }
            if status.audio {
                status.error = None;
            }
        }
        HelperEvent::Error { message } => status.error = Some(clip(message, MAX_ERROR_CHARS)),
        HelperEvent::Devices { .. } => {}
    }
    *status != before
}

fn clip(text: &str, max: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(max).collect()
}

// ----- Saved choice: which phone and where calls should play. Not secret. -----

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    address: Option<String>,
    #[serde(default)]
    prefer: Route,
}

fn saved_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/uz.bellissimo.smsbridge/voice.json"))
}

fn load_saved() -> Saved {
    saved_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<Saved>(&s).ok())
        .map(|mut s| {
            s.address = s.address.and_then(|a| validate_address(&a).ok());
            s
        })
        .unwrap_or_default()
}

fn save(saved: &Saved) -> Result<(), String> {
    let path = saved_path().ok_or("Can't find the app's support folder.")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Can't save the choice: {e}"))?;
    }
    let text = serde_json::to_string(saved).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("Can't save the choice: {e}"))
}

// ----- Runtime -----

pub struct Voice {
    tx: mpsc::UnboundedSender<String>,
    rx: Mutex<Option<mpsc::UnboundedReceiver<String>>>,
    status: Mutex<VoiceStatus>,
    waiters: Mutex<Vec<oneshot::Sender<Vec<VoiceDevice>>>>,
}

impl Voice {
    pub fn new() -> Arc<Self> {
        let saved = load_saved();
        let (tx, rx) = mpsc::unbounded_channel();
        Arc::new(Self {
            tx,
            rx: Mutex::new(Some(rx)),
            status: Mutex::new(VoiceStatus {
                address: saved.address,
                prefer: saved.prefer,
                link: "off".into(),
                call: "idle".into(),
                ..VoiceStatus::default()
            }),
            waiters: Mutex::new(Vec::new()),
        })
    }

    pub fn status(&self) -> VoiceStatus {
        self.status.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn update(&self, f: impl FnOnce(&mut VoiceStatus)) -> VoiceStatus {
        let mut status = self.status.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut status);
        status.clone()
    }

    fn send(&self, line: String) -> Result<(), String> {
        if !self.status().available {
            return Err("Call audio is starting. Try again in a few seconds.".into());
        }
        self.tx.send(line).map_err(|_| "Call audio has stopped. Restart SMS Bridge.".to_string())
    }

    pub async fn devices(&self) -> Result<Vec<VoiceDevice>, String> {
        let (tx, rx) = oneshot::channel();
        self.waiters.lock().unwrap_or_else(|e| e.into_inner()).push(tx);
        self.send(command("devices"))?;
        tokio::time::timeout(DEVICES_TIMEOUT, rx)
            .await
            .map_err(|_| "Bluetooth did not answer. Check that Bluetooth is on.".to_string())?
            .map_err(|_| "Call audio has stopped. Restart SMS Bridge.".to_string())
    }

    pub fn connect(&self, address: &str) -> Result<VoiceStatus, String> {
        let address = validate_address(address)?;
        let prefer = self.status().prefer;
        save(&Saved { address: Some(address.clone()), prefer })?;
        self.send(connect_command(&address))?;
        Ok(self.update(|s| {
            s.address = Some(address);
            s.error = None;
        }))
    }

    pub fn forget(&self) -> Result<VoiceStatus, String> {
        let prefer = self.status().prefer;
        save(&Saved { address: None, prefer })?;
        let _ = self.send(command("disconnect"));
        Ok(self.update(|s| {
            s.address = None;
            s.device = None;
            s.link = "off".into();
            s.error = None;
        }))
    }

    pub fn route(&self, route: Route) -> Result<(), String> {
        let status = self.status();
        if status.link != "connected" {
            return Err("Connect the phone for call audio first (Bluetooth hands-free).".into());
        }
        self.send(route_command("route", route))
    }

    pub fn prefer(&self, route: Route) -> Result<VoiceStatus, String> {
        let address = self.status().address;
        save(&Saved { address, prefer: route })?;
        let _ = self.send(route_command("prefer", route));
        Ok(self.update(|s| s.prefer = route))
    }
}

fn helper_path() -> Option<PathBuf> {
    let path = std::env::current_exe().ok()?.parent()?.join("voice-helper");
    path.is_file().then_some(path)
}

fn emit(app: &AppHandle, status: &VoiceStatus) {
    let _ = app.emit("voice", status);
}

/// Keeps the helper running for the life of the app.
pub async fn run(app: AppHandle, voice: Arc<Voice>) {
    let Some(mut rx) = voice.rx.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    let Some(path) = helper_path() else {
        tracing::warn!("voice-helper is missing from the app bundle; call audio on the Mac is off");
        let status = voice.update(|s| s.error = Some("Call audio component is missing. Reinstall SMS Bridge.".into()));
        emit(&app, &status);
        return;
    };

    loop {
        let mut child = match tokio::process::Command::new(&path)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
        {
            Ok(child) => child,
            Err(e) => {
                tracing::warn!(error = %e, "could not start voice-helper");
                tokio::time::sleep(RESTART_DELAY).await;
                continue;
            }
        };
        let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            tokio::time::sleep(RESTART_DELAY).await;
            continue;
        };
        tracing::info!("voice-helper started");

        // Restore the saved choice.
        let saved = voice.status();
        let mut startup = vec![route_command("prefer", saved.prefer)];
        if let Some(address) = &saved.address {
            startup.push(connect_command(address));
        }
        let mut ok = true;
        for line in startup {
            ok &= stdin.write_all(format!("{line}\n").as_bytes()).await.is_ok();
        }
        let status = voice.update(|s| s.available = ok);
        emit(&app, &status);

        let mut lines = BufReader::new(stdout).lines();
        loop {
            tokio::select! {
                line = lines.next_line() => match line {
                    Ok(Some(line)) => handle_line(&app, &voice, &line),
                    _ => break,
                },
                cmd = rx.recv() => match cmd {
                    Some(cmd) => {
                        if stdin.write_all(format!("{cmd}\n").as_bytes()).await.is_err() { break; }
                    }
                    None => return,
                },
            }
        }

        let _ = child.kill().await;
        tracing::warn!("voice-helper stopped; restarting");
        voice.waiters.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let status = voice.update(|s| {
            s.available = false;
            s.link = "off".into();
            s.sco = false;
            s.audio = false;
            s.call = "idle".into();
        });
        emit(&app, &status);
        tokio::time::sleep(RESTART_DELAY).await;
    }
}

fn handle_line(app: &AppHandle, voice: &Voice, line: &str) {
    let Some(event) = parse_event(line) else {
        tracing::debug!("ignored a line from voice-helper");
        return;
    };
    if let HelperEvent::Devices { devices } = &event {
        let devices: Vec<VoiceDevice> = devices
            .iter()
            .filter_map(|d| {
                Some(VoiceDevice { name: clip(&d.name, 80), address: validate_address(&d.address).ok()?, connected: d.connected })
            })
            .collect();
        for waiter in voice.waiters.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
            let _ = waiter.send(devices.clone());
        }
        return;
    }
    if let HelperEvent::Error { message } = &event {
        tracing::info!(message = %clip(message, MAX_ERROR_CHARS), "voice-helper");
    }
    if let HelperEvent::State { link, sco, call, audio, prefer, .. } = &event {
        tracing::info!(link = %clip(link, 20), sco, call = %clip(call, 20), audio, prefer = ?prefer, "voice state");
    }
    let mut changed = false;
    let status = voice.update(|s| changed = apply(s, &event));
    if changed {
        emit(app, &status);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_checked_and_normalised() {
        assert_eq!(validate_address("AA:BB:CC:00:11:22").unwrap(), "aa-bb-cc-00-11-22");
        assert_eq!(validate_address(" aa-bb-cc-00-11-22 ").unwrap(), "aa-bb-cc-00-11-22");
        assert!(validate_address("aa-bb-cc-00-11").is_err());
        assert!(validate_address("aa-bb-cc-00-11-2g").is_err());
        assert!(validate_address("aa-bb-cc-00-11-22\n{\"cmd\":\"quit\"}").is_err());
    }

    #[test]
    fn routes_parse() {
        assert_eq!(Route::parse("mac").unwrap(), Route::Mac);
        assert_eq!(Route::parse("phone").unwrap(), Route::Phone);
        assert!(Route::parse("speaker").is_err());
    }

    #[test]
    fn commands_are_single_json_lines() {
        let line = connect_command("aa-bb-cc-00-11-22");
        assert!(!line.contains('\n'));
        let v: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["cmd"], "connect");
        assert_eq!(route_command("route", Route::Phone), r#"{"cmd":"route","to":"phone"}"#);
    }

    #[test]
    fn helper_events_parse() {
        let state = r#"{"audio":true,"call":"active","device":"Pixel","event":"state","link":"connected","prefer":"mac","sco":true}"#;
        assert_eq!(
            parse_event(state),
            Some(HelperEvent::State {
                link: "connected".into(),
                device: Some("Pixel".into()),
                sco: true,
                call: "active".into(),
                audio: true,
                prefer: Route::Mac
            })
        );
        let devices = r#"{"event":"devices","devices":[{"name":"Pixel","address":"aa-bb-cc-00-11-22","connected":false}]}"#;
        assert!(matches!(parse_event(devices), Some(HelperEvent::Devices { devices }) if devices.len() == 1));
        assert!(parse_event(r#"{"event":"error","message":"x"}"#).is_some());
        assert!(parse_event("garbage").is_none());
        assert!(parse_event(r#"{"event":"unknown"}"#).is_none());
        assert!(parse_event(&"x".repeat(MAX_LINE + 1)).is_none());
    }

    #[test]
    fn status_follows_events_and_errors_clear_when_audio_works() {
        let mut status = VoiceStatus { link: "off".into(), call: "idle".into(), ..Default::default() };
        assert!(apply(&mut status, &HelperEvent::Error { message: "no mic\u{7}".into() }));
        assert_eq!(status.error.as_deref(), Some("no mic"));
        let active = HelperEvent::State {
            link: "connected".into(),
            device: Some("Pixel".into()),
            sco: true,
            call: "active".into(),
            audio: true,
            prefer: Route::Mac,
        };
        assert!(apply(&mut status, &active));
        assert!(status.audio && status.error.is_none());
        assert!(!apply(&mut status, &active), "same state twice is not a change");
    }

    #[test]
    fn long_error_text_is_clipped() {
        let mut status = VoiceStatus::default();
        apply(&mut status, &HelperEvent::Error { message: "e".repeat(1000) });
        assert_eq!(status.error.unwrap().chars().count(), MAX_ERROR_CHARS);
    }
}
