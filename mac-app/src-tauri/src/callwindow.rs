//! The incoming-call banner: a small always-on-top window at the top right of the screen, like
//! FaceTime's, with Answer and Decline, plus a repeating ring sound while the phone rings.

use crate::calls::keeps_ringing;
use crate::state::AppState;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "call";
const WIDTH: f64 = 380.0;
const HEIGHT: f64 = 92.0;
/// Distance from the screen edge and below the menu bar, in points.
const MARGIN: f64 = 16.0;
const MENU_BAR: f64 = 38.0;
/// Stop ringing after this long even if the phone never reports the call ending.
const MAX_RING: Duration = Duration::from_secs(45);
const RING_PAUSE: Duration = Duration::from_millis(1_200);
const RING_SOUND: &str = "/System/Library/Sounds/Funk.aiff";

/// Creates the banner hidden, once at start-up, so showing it later is instant.
pub fn create(app: &AppHandle) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("call.html".into()))
        .title("Incoming call")
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .focused(false)
        .visible(false)
        .build()?;
    Ok(())
}

/// Shows the banner at the top right of the main screen. False if it could not be shown.
pub fn show(app: &AppHandle) -> bool {
    let Some(window) = app.get_webview_window(LABEL) else { return false };
    if let (Ok(Some(monitor)), Ok(size)) = (app.primary_monitor(), window.outer_size()) {
        let scale = monitor.scale_factor();
        let origin = monitor.position();
        let x = origin.x + monitor.size().width as i32 - size.width as i32 - (MARGIN * scale) as i32;
        let y = origin.y + (MENU_BAR * scale) as i32;
        let _ = window.set_position(PhysicalPosition::new(x, y));
    }
    window.show().is_ok()
}

pub fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}

/// Plays the ring sound again and again until this call stops ringing.
pub fn start_ringing(app: &AppHandle, state: &Arc<AppState>, call_id: String) {
    let state = state.clone();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let started = std::time::Instant::now();
        while started.elapsed() < MAX_RING && keeps_ringing(state.current_call().as_ref(), &call_id) {
            let _ = tokio::process::Command::new("/usr/bin/afplay").arg(RING_SOUND).status().await;
            tokio::time::sleep(RING_PAUSE).await;
        }
        if !keeps_ringing(state.current_call().as_ref(), &call_id) {
            hide(&app);
        }
    });
}
