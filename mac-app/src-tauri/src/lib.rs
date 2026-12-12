//! SMS Bridge for macOS.
//!
//! Background tasks:
//! * `lan`   - WebSocket server on the local network + mDNS advertisement (preferred path).
//! * `usb`   - keeps `adb reverse` set up while USB is the selected link (frames arrive via `lan`).
//! * `ble`   - Bluetooth LE central that connects to the phone while Bluetooth is selected.
//! * `clipsync` - shares short copied text with the phone's clipboard.
//! * `voice` - Swift helper: Bluetooth hands-free so call audio plays on the Mac.
//! * `relay` - outbound WebSocket to the self-hosted relay (last-resort fallback).
//! All of them hand raw frames to `router`, which decrypts them and updates `state`.

mod ble;
mod callwindow;
mod calls;
mod clipsync;
mod commands;
mod delivery;
mod lan;
mod links;
mod prefs;
mod relay;
mod router;
mod state;
mod store;
mod tray;
mod usb;
mod voice;

use std::sync::Arc;
use tauri::{Manager, WindowEvent};
use tauri_plugin_notification::NotificationExt;
use tracing_subscriber::EnvFilter;

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .init();

    let state = Arc::new(state::AppState::load());
    let voice = voice::Voice::new();
    let clip = Arc::new(clipsync::ClipSync::load());

    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(state.clone())
        .manage(voice.clone())
        .manage(clip.clone())
        .setup(move |app| {
            let _ = app.notification().request_permission();
            tray::build(app.handle())?;
            callwindow::create(app.handle())?;
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(lan::run_server(handle.clone(), state.clone()));
            tauri::async_runtime::spawn(lan::run_mdns(state.clone()));
            tauri::async_runtime::spawn(usb::run(handle.clone(), state.clone()));
            tauri::async_runtime::spawn(ble::run(handle.clone(), state.clone()));
            tauri::async_runtime::spawn(voice::run(handle.clone(), voice.clone()));
            tauri::async_runtime::spawn(clipsync::run(handle.clone(), state.clone(), clip.clone()));
            tauri::async_runtime::spawn(delivery::run(handle.clone(), state.clone()));
            tauri::async_runtime::spawn(relay::run_client(handle, state.clone()));
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window keeps the app in the menu bar, like Messages keeps syncing.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_status,
            commands::start_pairing,
            commands::cancel_pairing,
            commands::unpair,
            commands::set_link_mode,
            commands::list_messages,
            commands::send_reply,
            commands::copy_otp,
            commands::open_link,
            commands::call_action,
            commands::current_call,
            commands::voice_status,
            commands::voice_devices,
            commands::voice_connect,
            commands::voice_forget,
            commands::voice_route,
            commands::voice_prefer,
            commands::clipboard_sync,
            commands::set_clipboard_sync,
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| {
            tracing::error!(error = %e, "SMS Bridge failed to start");
            std::process::exit(1);
        });
}

/// Shows and focuses the main window (from the tray).
pub(crate) fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
