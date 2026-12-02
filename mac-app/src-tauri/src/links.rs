//! Opening links from messages. The text comes from other people's phones, so a link is only
//! opened after it passes `validate_link`, and it is handed to macOS `open` as a single
//! argument (no shell involved).

use url::Url;

const MAX_LINK_LEN: usize = 2_048;

/// Returns the normalised URL if it is a plain web link that is safe to hand to the browser.
pub fn validate_link(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > MAX_LINK_LEN || raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("That link is not valid.".into());
    }
    let url = Url::parse(raw).map_err(|_| "That link is not valid.".to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only web links can be opened.".into());
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err("That link has no address.".into());
    }
    // "https://bank.example@evil.example" shows one host and goes to another.
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Links with a user name or password are not opened.".into());
    }
    Ok(url.into())
}

#[cfg(target_os = "macos")]
pub fn open_in_browser(url: &str) -> Result<(), String> {
    let status = std::process::Command::new("/usr/bin/open")
        .arg("--")
        .arg(url)
        .status()
        .map_err(|e| format!("Could not open the browser: {e}"))?;
    if status.success() { Ok(()) } else { Err("Could not open the browser.".into()) }
}

#[cfg(not(target_os = "macos"))]
pub fn open_in_browser(_url: &str) -> Result<(), String> {
    Err("Opening links is only supported on macOS.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_web_links() {
        assert_eq!(validate_link("https://pay.example.com/o?id=7").unwrap(), "https://pay.example.com/o?id=7");
        assert_eq!(validate_link(" http://example.com ").unwrap(), "http://example.com/");
        assert!(validate_link("https://localhost:8080/x").is_ok());
    }

    #[test]
    fn rejects_other_schemes() {
        for bad in ["javascript:alert(1)", "file:///etc/passwd", "ftp://x.example", "data:text/html,hi", "tel:+1", "-a"] {
            assert!(validate_link(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn rejects_malformed_and_deceptive_links() {
        assert!(validate_link("").is_err());
        assert!(validate_link("https://").is_err());
        assert!(validate_link("https://a.example/ b").is_err());
        assert!(validate_link("https://bank.example@evil.example/").is_err());
        assert!(validate_link("https://user:pw@evil.example/").is_err());
        assert!(validate_link(&format!("https://a.example/{}", "x".repeat(MAX_LINK_LEN))).is_err());
    }
}
