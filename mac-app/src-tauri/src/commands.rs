//! Commands the UI can call. All input is validated here, not in JavaScript.

use crate::clipsync::ClipSync;
use crate::router;
use crate::state::{AppState, Status, UiMessage};
use bridge_core::link::LinkMode;
use bridge_core::protocol::{new_id, now_ms, CallCommand, Envelope, Payload};
use regex::Regex;
use serde::Serialize;
use std::sync::{Arc, LazyLock};
use tauri::{AppHandle, Emitter, State};

const MAX_REPLY_CHARS: usize = 1_600; // ten SMS parts

static PHONE_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\+?[0-9]{3,20}$").expect("valid regex"));

type AppStateRef<'a> = State<'a, Arc<AppState>>;

#[tauri::command]
pub fn get_status(state: AppStateRef<'_>) -> Status {
    state.status()
}

#[derive(Serialize)]
pub struct PairingCode {
    qr_svg: String,
}

/// Relay must be `wss://`. Plain `ws://` is accepted only for a relay on this Mac during development.
fn validate_relay_url(raw: &str) -> Result<String, String> {
    let url = raw.trim().trim_end_matches('/');
    if url.is_empty() {
        return Ok(String::new());
    }
    let local_dev = url.starts_with("ws://localhost:") || url.starts_with("ws://127.0.0.1:");
    if !(url.starts_with("wss://") || local_dev) || url.len() > 200 || url.contains(char::is_whitespace) {
        return Err("Relay address must start with wss:// (for example wss://relay.example.com).".into());
    }
    Ok(url.to_owned())
}

#[tauri::command]
pub fn start_pairing(app: AppHandle, state: AppStateRef<'_>, relay_url: String) -> Result<PairingCode, String> {
    let relay_url = validate_relay_url(&relay_url)?;
    let qr = state.begin_pairing(relay_url)?;
    let payload = serde_json::to_string(&qr).map_err(|e| e.to_string())?;
    let code = qrcode::QrCode::new(payload.as_bytes()).map_err(|e| e.to_string())?;
    let qr_svg = code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(240, 240)
        .quiet_zone(true)
        .build();
    router::emit_status(&app, &state);
    Ok(PairingCode { qr_svg })
}

/// Selects the link (`wifi`, `usb` or `bluetooth`). The background tasks react at once.
#[tauri::command]
pub fn set_link_mode(app: AppHandle, state: AppStateRef<'_>, mode: String) -> Result<(), String> {
    let mode = LinkMode::parse(&mode).ok_or("Unknown connection type.")?;
    state.set_mode(mode)?;
    router::emit_status(&app, &state);
    Ok(())
}

#[tauri::command]
pub fn cancel_pairing(app: AppHandle, state: AppStateRef<'_>) {
    state.cancel_pairing();
    router::emit_status(&app, &state);
}

#[tauri::command]
pub fn unpair(app: AppHandle, state: AppStateRef<'_>) -> Result<(), String> {
    state.unpair()?;
    router::emit_status(&app, &state);
    Ok(())
}

#[tauri::command]
pub fn list_messages(state: AppStateRef<'_>) -> Vec<UiMessage> {
    state.messages()
}

#[tauri::command]
pub fn send_reply(state: AppStateRef<'_>, address: String, body: String) -> Result<UiMessage, String> {
    let address = address.trim().replace([' ', '-', '(', ')'], "");
    if !PHONE_NUMBER.is_match(&address) {
        return Err("This sender can't receive replies (it isn't a phone number).".into());
    }
    let body = body.trim().to_owned();
    if body.is_empty() {
        return Err("Type a message first.".into());
    }
    if body.chars().count() > MAX_REPLY_CHARS {
        return Err(format!("Message is too long. Keep it under {MAX_REPLY_CHARS} characters."));
    }
    let request_id = new_id();
    state.send(&Envelope::new(Payload::SendSms {
        request_id: request_id.clone(),
        address: address.clone(),
        body: body.clone(),
    }))?;
    let message = UiMessage {
        id: request_id,
        address,
        contact_name: None,
        body,
        at: now_ms(),
        direction: "out",
        otp: None,
        status: Some("sending".into()),
        auto_copied: false,
    };
    state.push_message(message.clone());
    Ok(message)
}

#[tauri::command]
pub fn copy_otp(
    app: AppHandle,
    state: AppStateRef<'_>,
    clip: State<'_, Arc<ClipSync>>,
    message_id: Option<String>,
) -> Result<(), String> {
    let code = match message_id {
        Some(id) => state.otp_for(&id),
        None => state.latest_otp(),
    }
    .ok_or("No code found.")?;
    // The code came from the phone: copy it here without sending it back.
    clip.write(&app, &code)
}

/// Whether short text copied on this Mac goes to the phone's clipboard.
#[tauri::command]
pub fn clipboard_sync(clip: State<'_, Arc<ClipSync>>) -> bool {
    clip.enabled()
}

#[tauri::command]
pub fn set_clipboard_sync(clip: State<'_, Arc<ClipSync>>, on: bool) -> Result<bool, String> {
    clip.set_enabled(on)?;
    Ok(clip.enabled())
}

/// Answer, decline, hang up or dial. The phone does the real work; this only forwards a checked request.
#[tauri::command]
pub fn call_action(
    app: AppHandle,
    state: AppStateRef<'_>,
    action: CallCommand,
    address: Option<String>,
) -> Result<(), String> {
    let number = crate::calls::check_action(action, address.as_deref(), state.current_call().as_ref())?;
    state.send(&Envelope::new(Payload::CallAction { action, address: number }))?;
    if matches!(action, CallCommand::Answer | CallCommand::Decline) {
        crate::callwindow::hide(&app); // the banner has done its job
    }
    Ok(())
}

#[tauri::command]
pub fn current_call(state: AppStateRef<'_>) -> Option<crate::calls::UiCall> {
    state.current_call()
}

type VoiceRef<'a> = State<'a, Arc<crate::voice::Voice>>;

#[tauri::command]
pub fn voice_status(voice: VoiceRef<'_>) -> crate::voice::VoiceStatus {
    voice.status()
}

/// Paired Bluetooth phones the Mac could use for call audio.
#[tauri::command]
pub async fn voice_devices(voice: VoiceRef<'_>) -> Result<Vec<crate::voice::VoiceDevice>, String> {
    voice.devices().await
}

#[tauri::command]
pub fn voice_connect(app: AppHandle, voice: VoiceRef<'_>, address: String) -> Result<crate::voice::VoiceStatus, String> {
    let status = voice.connect(&address)?;
    let _ = app.emit("voice", &status);
    Ok(status)
}

#[tauri::command]
pub fn voice_forget(app: AppHandle, voice: VoiceRef<'_>) -> Result<crate::voice::VoiceStatus, String> {
    let status = voice.forget()?;
    let _ = app.emit("voice", &status);
    Ok(status)
}

/// Moves the voice of the current call to the Mac or back to the phone.
#[tauri::command]
pub fn voice_route(voice: VoiceRef<'_>, to: String) -> Result<(), String> {
    voice.route(crate::voice::Route::parse(&to)?)
}

/// Where new calls should play when the phone is connected for call audio.
#[tauri::command]
pub fn voice_prefer(app: AppHandle, voice: VoiceRef<'_>, to: String) -> Result<crate::voice::VoiceStatus, String> {
    let status = voice.prefer(crate::voice::Route::parse(&to)?)?;
    let _ = app.emit("voice", &status);
    Ok(status)
}

/// Opens a link from a message in the default browser. Validated here, not in JavaScript.
#[tauri::command]
pub fn open_link(url: String) -> Result<(), String> {
    crate::links::open_in_browser(&crate::links::validate_link(&url)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_url_rules() {
        assert_eq!(validate_relay_url("").unwrap(), "");
        assert_eq!(validate_relay_url(" wss://relay.example.com/ ").unwrap(), "wss://relay.example.com");
        assert!(validate_relay_url("ws://relay.example.com").is_err());
        assert!(validate_relay_url("http://relay.example.com").is_err());
        assert!(validate_relay_url("ws://localhost:8080").is_ok());
    }

    #[test]
    fn phone_number_rules() {
        assert!(PHONE_NUMBER.is_match("+998XXXXXXXXX".replace('X', "0").as_str()));
        assert!(PHONE_NUMBER.is_match("1234"));
        assert!(!PHONE_NUMBER.is_match("Bellissimo"));
        assert!(!PHONE_NUMBER.is_match("+99"));
    }
}
