//! Menu bar icon: shows the connection at a glance (a coloured dot on the icon and a status line
//! in the menu), opens the window, copies the latest code, quits.

use crate::state::{AppState, Status};
use std::sync::{Arc, Mutex};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};

const TRAY_ID: &str = "main";
const GREEN: [u8; 4] = [0x22, 0xA0, 0x6B, 0xFF];
const AMBER: [u8; 4] = [0xE5, 0xA0, 0x0D, 0xFF];
const GREY: [u8; 4] = [0x9A, 0xA1, 0xAE, 0xFF];

/// What the menu bar shows, kept so the icon is only redrawn when something changed.
pub struct TrayStatus {
    item: MenuItem<Wry>,
    shown: Mutex<Option<(String, [u8; 4])>>,
}

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let status = MenuItem::with_id(app, "status", "Starting…", false, None::<&str>)?;
    let open = MenuItem::with_id(app, "open", "Open SMS Bridge", true, None::<&str>)?;
    let copy = MenuItem::with_id(app, "copy_code", "Copy latest code", true, Some("CmdOrCtrl+Shift+C"))?;
    let separator = PredefinedMenuItem::separator(app)?;
    let separator2 = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit SMS Bridge", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&status, &separator, &open, &copy, &separator2, &quit])?;

    let mut tray = TrayIconBuilder::with_id(TRAY_ID).tooltip("SMS Bridge").menu(&menu);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_menu_event(|app, event| match event.id.as_ref() {
        "open" => crate::show_main_window(app),
        "copy_code" => {
            let state = app.state::<Arc<AppState>>();
            if let Some(code) = state.latest_otp() {
                let _ = app.state::<Arc<crate::clipsync::ClipSync>>().write(app, &code);
            }
        }
        "quit" => app.exit(0),
        _ => {}
    })
    .build(app)?;
    app.manage(TrayStatus { item: status, shown: Mutex::new(None) });
    let state = app.state::<Arc<AppState>>().inner().clone();
    update(app, &state.status());
    Ok(())
}

/// The status line and dot colour for a status. Pure so it can be tested.
pub fn describe(status: &Status) -> (String, [u8; 4]) {
    let phone = status.phone_name.as_deref().unwrap_or("phone");
    match status.phase {
        "connected" => {
            let how = match status.link {
                "wifi" => "over Wi-Fi",
                "usb" => "over USB",
                "bluetooth" => "over Bluetooth",
                "relay" => "through the relay",
                _ => "",
            };
            (format!("Connected to {phone} {how}").trim_end().to_owned(), GREEN)
        }
        "connecting" => (format!("Connecting to {phone}…"), AMBER),
        "pairing" => ("Phone found, finishing pairing…".into(), AMBER),
        "waiting_for_scan" => ("Waiting for the phone to scan the code…".into(), AMBER),
        _ => ("Not paired".into(), GREY),
    }
}

/// Redraws the menu bar when the connection changes. Called from `router::emit_status`.
pub fn update(app: &AppHandle, status: &Status) {
    let Some(tray_status) = app.try_state::<TrayStatus>() else { return };
    let next = describe(status);
    {
        let mut shown = tray_status.shown.lock().unwrap_or_else(|p| p.into_inner());
        if shown.as_ref() == Some(&next) {
            return;
        }
        *shown = Some(next.clone());
    }
    let (text, colour) = next;
    let _ = tray_status.item.set_text(&text);
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_tooltip(Some(format!("SMS Bridge: {text}")));
        if let Some(icon) = app.default_window_icon() {
            let rgba = with_badge(icon.rgba(), icon.width(), icon.height(), colour);
            let _ = tray.set_icon(Some(Image::new_owned(rgba, icon.width(), icon.height())));
        }
    }
}

/// Copies an RGBA image and draws a status dot with a white ring in its bottom-right corner.
pub fn with_badge(rgba: &[u8], width: u32, height: u32, colour: [u8; 4]) -> Vec<u8> {
    let mut out = rgba.to_vec();
    let size = width.min(height) as f32;
    let radius = size * 0.2;
    let ring = radius + size * 0.05;
    let (cx, cy) = (width as f32 - ring - 1.0, height as f32 - ring - 1.0);
    for y in 0..height {
        for x in 0..width {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let pixel = if d <= radius {
                colour
            } else if d <= ring {
                [0xFF, 0xFF, 0xFF, 0xFF]
            } else {
                continue;
            };
            let i = ((y * width + x) * 4) as usize;
            if i + 4 <= out.len() {
                out[i..i + 4].copy_from_slice(&pixel);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(phase: &'static str, link: &'static str) -> Status {
        Status {
            paired: phase == "connected" || phase == "connecting",
            pairing: false,
            phone_name: Some("Galaxy".into()),
            link,
            mode: "wifi",
            hint: None,
            relay_url: None,
            phase,
            since_ms: None,
            pairing_expires_ms: None,
        }
    }

    #[test]
    fn each_phase_has_its_own_line_and_colour() {
        assert_eq!(describe(&status("connected", "usb")), ("Connected to Galaxy over USB".into(), GREEN));
        assert_eq!(describe(&status("connected", "relay")).0, "Connected to Galaxy through the relay");
        assert_eq!(describe(&status("connecting", "offline")), ("Connecting to Galaxy…".into(), AMBER));
        assert_eq!(describe(&status("pairing", "offline")).1, AMBER);
        assert_eq!(describe(&status("waiting_for_scan", "offline")).1, AMBER);
        assert_eq!(describe(&status("unpaired", "offline")), ("Not paired".into(), GREY));
    }

    #[test]
    fn badge_sits_in_the_bottom_right_and_leaves_the_rest() {
        let (w, h) = (40u32, 40u32);
        let blank = vec![0u8; (w * h * 4) as usize];
        let out = with_badge(&blank, w, h, GREEN);
        let at = |x: u32, y: u32| &out[((y * w + x) * 4) as usize..((y * w + x) * 4 + 4) as usize];
        assert_eq!(at(0, 0), &[0, 0, 0, 0], "top-left untouched");
        assert_eq!(at(w - 11, h - 11), &GREEN, "badge centre is the status colour");
        assert_eq!(out.len(), blank.len());
    }

    #[test]
    fn badge_ignores_a_short_buffer() {
        let out = with_badge(&[0u8; 8], 40, 40, AMBER);
        assert_eq!(out.len(), 8);
    }
}
