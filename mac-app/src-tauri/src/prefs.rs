//! Small, non-secret choices kept as plain files in the app's support folder.

use bridge_core::link::LinkMode;
use std::path::PathBuf;

const LINK_MODE_FILE: &str = "link_mode";
const CLIP_SYNC_FILE: &str = "clipboard_sync";

fn path(file: &str) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/uz.bellissimo.smsbridge").join(file))
}

fn load(file: &str) -> Option<String> {
    path(file).and_then(|p| std::fs::read_to_string(p).ok()).map(|s| s.trim().to_owned())
}

fn save(file: &str, value: &str) -> Result<(), String> {
    let path = path(file).ok_or("Can't find the app's support folder.")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Can't save the choice: {e}"))?;
    }
    std::fs::write(&path, value).map_err(|e| format!("Can't save the choice: {e}"))
}

/// Missing, unreadable or unknown content means the default (Wi-Fi).
pub fn load_mode() -> LinkMode {
    load(LINK_MODE_FILE).and_then(|s| LinkMode::parse(&s)).unwrap_or_default()
}

pub fn save_mode(mode: LinkMode) -> Result<(), String> {
    save(LINK_MODE_FILE, mode.as_str())
}

/// Sharing copied text with the phone is on unless the user turned it off.
pub fn load_clip_sync() -> bool {
    parse_switch(load(CLIP_SYNC_FILE).as_deref())
}

pub fn save_clip_sync(on: bool) -> Result<(), String> {
    save(CLIP_SYNC_FILE, if on { "on" } else { "off" })
}

/// Only an explicit "off" turns the switch off; a missing or damaged file keeps the default.
fn parse_switch(stored: Option<&str>) -> bool {
    stored != Some("off")
}

#[cfg(test)]
mod tests {
    use super::parse_switch;

    #[test]
    fn switch_is_on_unless_saved_off() {
        assert!(parse_switch(None));
        assert!(parse_switch(Some("on")));
        assert!(parse_switch(Some("garbage")));
        assert!(!parse_switch(Some("off")));
    }
}
