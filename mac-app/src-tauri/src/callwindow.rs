//! The incoming-call banner: a small always-on-top window at the top right of the screen, like
//! FaceTime's, with Answer and Decline, plus a repeating ring sound while the phone rings.

use crate::calls::keeps_ringing;
use crate::state::AppState;
use std::path::Path;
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
const PLAYER: &str = "/usr/bin/afplay";
/// How often a playing ring checks whether the call is still ringing.
const RING_POLL: Duration = Duration::from_millis(200);
/// Ring tunes shipped with macOS (the ones FaceTime uses), best first. The last entry is a
/// short alert sound that exists on every Mac and is the fallback.
const RING_SOUNDS: [&str; 3] = [
    "/System/Library/PrivateFrameworks/ToneLibrary.framework/Versions/A/Resources/Ringtones/Opening.m4r",
    "/System/Library/PrivateFrameworks/ToneLibrary.framework/Versions/A/Resources/Ringtones/Marimba.m4r",
    "/System/Library/Sounds/Funk.aiff",
];

/// The first sound of `candidates` that exists, or the last one if none does.
fn pick_ring_sound<'a>(candidates: &[&'a str], exists: impl Fn(&Path) -> bool) -> &'a str {
    candidates
        .iter()
        .copied()
        .find(|c| exists(Path::new(c)))
        .or_else(|| candidates.last().copied())
        .unwrap_or("/System/Library/Sounds/Funk.aiff")
}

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

/// Plays `sound` once, and stops it at once if `keep_going` turns false (the tune is several
/// seconds long, so the call can be answered or end while it plays).
async fn play_while(player: &str, sound: &str, keep_going: &impl Fn() -> bool) {
    let Ok(mut child) = tokio::process::Command::new(player).arg(sound).kill_on_drop(true).spawn() else {
        return;
    };
    loop {
        tokio::select! {
            _ = child.wait() => return,
            _ = tokio::time::sleep(RING_POLL) => {
                if !keep_going() {
                    let _ = child.kill().await;
                    return;
                }
            }
        }
    }
}

/// Plays the ring sound again and again until this call stops ringing.
pub fn start_ringing(app: &AppHandle, state: &Arc<AppState>, call_id: String) {
    let state = state.clone();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let sound = pick_ring_sound(&RING_SOUNDS, |p| p.is_file());
        let started = std::time::Instant::now();
        let ringing = || keeps_ringing(state.current_call().as_ref(), &call_id);
        while started.elapsed() < MAX_RING && ringing() {
            play_while(PLAYER, sound, &ringing).await;
            tokio::time::sleep(RING_PAUSE).await;
        }
        if !keeps_ringing(state.current_call().as_ref(), &call_id) {
            hide(&app);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_existing_sound_is_used() {
        let all = ["/a/tune.m4r", "/b/other.m4r", "/c/alert.aiff"];
        assert_eq!(pick_ring_sound(&all, |_| true), "/a/tune.m4r");
        assert_eq!(pick_ring_sound(&all, |p| p != Path::new("/a/tune.m4r")), "/b/other.m4r");
        assert_eq!(pick_ring_sound(&all, |p| p == Path::new("/c/alert.aiff")), "/c/alert.aiff");
    }

    #[test]
    fn last_sound_is_the_fallback_when_none_exists() {
        let all = ["/a/tune.m4r", "/c/alert.aiff"];
        assert_eq!(pick_ring_sound(&all, |_| false), "/c/alert.aiff");
        assert_eq!(pick_ring_sound(&[], |_| false), "/System/Library/Sounds/Funk.aiff");
    }

    #[test]
    fn shipped_list_ends_with_a_system_alert_and_starts_with_a_tune() {
        assert!(RING_SOUNDS[0].ends_with(".m4r"));
        assert!(RING_SOUNDS[RING_SOUNDS.len() - 1].starts_with("/System/Library/Sounds/"));
    }

    #[tokio::test]
    async fn playback_stops_as_soon_as_the_call_stops_ringing() {
        // `sleep 30` stands in for a long tune: if it were not killed this would take 30 s.
        let checks = std::sync::atomic::AtomicUsize::new(0);
        let keep_going = || checks.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < 2;
        let start = std::time::Instant::now();
        play_while("/bin/sleep", "30", &keep_going).await;
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn playback_ends_by_itself_when_the_sound_finishes() {
        let start = std::time::Instant::now();
        play_while("/bin/sleep", "0.1", &|| true).await;
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn a_missing_player_does_not_hang_or_panic() {
        play_while("/nonexistent/player", "x", &|| true).await;
    }
}
