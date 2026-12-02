//! The selected link is not a secret, so it is a small plain file in the app's support folder.

use bridge_core::link::LinkMode;
use std::path::PathBuf;

fn path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/uz.bellissimo.smsbridge/link_mode"))
}

/// Missing, unreadable or unknown content means the default (Wi-Fi).
pub fn load_mode() -> LinkMode {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| LinkMode::parse(s.trim()))
        .unwrap_or_default()
}

pub fn save_mode(mode: LinkMode) -> Result<(), String> {
    let path = path().ok_or("Can't find the app's support folder.")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Can't save the choice: {e}"))?;
    }
    std::fs::write(&path, mode.as_str()).map_err(|e| format!("Can't save the choice: {e}"))
}
