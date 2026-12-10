//! Shares short copied text between this Mac and the phone (rules in `bridge_core::clip`).
//!
//! * Mac -> phone is automatic: the clipboard is checked twice a second and a new short copy is
//!   sent while the switch is on. Copies made while the phone is offline are not queued.
//! * Phone -> Mac arrives as a `ClipboardText` message, sent when the user taps the tile or
//!   shares text to SMS Bridge on the phone.
//!
//! Every write the app makes to the clipboard goes through [`ClipSync::write`], so text that came
//! from the phone, or a code the app copied, is never sent back. Clipboard text is never logged.

use crate::state::AppState;
use bridge_core::clip::{shareable, ClipWatch};
use bridge_core::protocol::{Envelope, Payload};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::AppHandle;
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_notification::NotificationExt;

const POLL_EVERY: Duration = Duration::from_millis(500);

pub struct ClipSync {
    /// Held across each clipboard read or write, so a reading never falls between a write and its note.
    watch: Mutex<ClipWatch>,
    enabled: AtomicBool,
}

impl ClipSync {
    pub fn new(enabled: bool) -> Self {
        Self { watch: Mutex::new(ClipWatch::new()), enabled: AtomicBool::new(enabled) }
    }

    pub fn load() -> Self {
        Self::new(crate::prefs::load_clip_sync())
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, on: bool) -> Result<(), String> {
        crate::prefs::save_clip_sync(on)?;
        self.enabled.store(on, Ordering::Relaxed);
        Ok(())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ClipWatch> {
        self.watch.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Puts `text` on the Mac clipboard without sending it to the phone.
    pub fn write(&self, app: &AppHandle, text: &str) -> Result<(), String> {
        let mut watch = self.lock();
        app.clipboard().write_text(text.to_owned()).map_err(|e| e.to_string())?;
        watch.note_own_write(text);
        Ok(())
    }

    /// One look at the clipboard. Returns a new copy to send, if sharing is on.
    fn check(&self, app: &AppHandle) -> Option<String> {
        let mut watch = self.lock();
        // No text on the clipboard (empty, an image, files) reads as an error: treat it as empty.
        let current = app.clipboard().read_text().unwrap_or_default();
        // Always observe, also while switched off, so turning it on never sends an old copy.
        let new = watch.observe(&current);
        new.filter(|_| self.enabled())
    }
}

/// Background task: sends new short copies on this Mac to the phone.
pub async fn run(app: AppHandle, state: Arc<AppState>, clip: Arc<ClipSync>) {
    let mut tick = tokio::time::interval(POLL_EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tick.tick().await;
        let Some(text) = clip.check(&app) else { continue };
        match state.send(&Envelope::new(Payload::ClipboardText { text })) {
            Ok(()) => tracing::info!("shared a copy with the phone"),
            Err(reason) => tracing::debug!(%reason, "copy not shared"),
        }
    }
}

/// Text the phone sent for this Mac's clipboard.
pub fn receive(app: &AppHandle, clip: &ClipSync, text: &str) {
    let Some(text) = shareable(text) else {
        tracing::debug!("ignored clipboard text from the phone: blank or too long");
        return;
    };
    if let Err(e) = clip.write(app, text) {
        tracing::warn!(error = %e, "could not put the phone's text on the clipboard");
        return;
    }
    tracing::info!("put text from the phone on the clipboard");
    let _ = app.notification().builder().title("Copied from phone").body("Paste it with ⌘V.").show();
}
