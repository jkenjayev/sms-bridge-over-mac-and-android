//! Menu bar icon: open the window, copy the latest code, quit.

use crate::state::AppState;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open SMS Bridge", true, None::<&str>)?;
    let copy = MenuItem::with_id(app, "copy_code", "Copy latest code", true, Some("CmdOrCtrl+Shift+C"))?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit SMS Bridge", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &copy, &separator, &quit])?;

    let mut tray = TrayIconBuilder::with_id("main").tooltip("SMS Bridge").menu(&menu);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_menu_event(|app, event| match event.id.as_ref() {
        "open" => crate::show_main_window(app),
        "copy_code" => {
            let state = app.state::<Arc<AppState>>();
            if let Some(code) = state.latest_otp() {
                let _ = app.clipboard().write_text(code);
            }
        }
        "quit" => app.exit(0),
        _ => {}
    })
    .build(app)?;
    Ok(())
}
