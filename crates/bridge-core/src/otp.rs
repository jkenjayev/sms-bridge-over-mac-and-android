//! Finds one-time codes in SMS text so the Mac can offer one-click copy.
//!
//! Only messages that mention a code-like keyword (English, Uzbek, Russian) are
//! considered, which keeps order numbers and amounts from being copied by mistake.

use regex::Regex;
use std::sync::LazyLock;

const KEYWORDS: &[&str] = &[
    "code", "otp", "password", "passcode", "verification", "pin",
    "kod", "parol", "tasdiq",
    "код", "пароль", "подтвержд",
];

static CANDIDATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[^\d])(\d{3}[- ]\d{3}|\d{4,8})(?:[^\d]|$)").expect("valid regex"));

/// Codes older than this are not auto-copied: they have almost certainly expired, and
/// copying them would overwrite whatever the user has on the clipboard now.
pub const AUTO_COPY_MAX_AGE_MS: i64 = 5 * 60 * 1000;

/// True when a code received at `received_at` (phone clock) should still be auto-copied at `now`.
pub fn fresh_for_auto_copy(received_at: i64, now: i64) -> bool {
    let age = now - received_at;
    // Allow a minute of clock skew in the other direction.
    (-60_000..=AUTO_COPY_MAX_AGE_MS).contains(&age)
}

pub fn extract_otp(body: &str) -> Option<String> {
    let lower = body.to_lowercase();
    let keyword_at = KEYWORDS.iter().filter_map(|k| lower.find(k)).min()?;
    let candidates: Vec<(usize, String)> = CANDIDATE
        .captures_iter(&lower)
        .filter_map(|c| c.get(1))
        .map(|m| (m.start(), m.as_str().replace(['-', ' '], "")))
        .collect();
    candidates
        .iter()
        .find(|(start, _)| *start > keyword_at)
        .or_else(|| candidates.first())
        .map(|(_, code)| code.clone())
}

#[cfg(test)]
mod tests {
    use super::{extract_otp, fresh_for_auto_copy, AUTO_COPY_MAX_AGE_MS};

    #[test]
    fn auto_copy_only_for_recent_codes() {
        let now = 1_000_000_000;
        assert!(fresh_for_auto_copy(now, now));
        assert!(fresh_for_auto_copy(now - AUTO_COPY_MAX_AGE_MS, now));
        assert!(!fresh_for_auto_copy(now - AUTO_COPY_MAX_AGE_MS - 1, now));
        assert!(fresh_for_auto_copy(now + 30_000, now));
        assert!(!fresh_for_auto_copy(now + 120_000, now));
    }

    #[test]
    fn finds_codes_in_three_languages() {
        assert_eq!(extract_otp("Your verification code: 4821").as_deref(), Some("4821"));
        assert_eq!(extract_otp("Kod: 123-456. Uni hech kimga bermang").as_deref(), Some("123456"));
        assert_eq!(extract_otp("Ваш код подтверждения 58213").as_deref(), Some("58213"));
        assert_eq!(extract_otp("Tasdiqlash kodi 9931, 2026 yil").as_deref(), Some("9931"));
        assert_eq!(extract_otp("771204 is your login code").as_deref(), Some("771204"));
    }

    #[test]
    fn ignores_messages_without_code_keywords() {
        assert_eq!(extract_otp("Payment 150000 so'm received"), None);
        assert_eq!(extract_otp("Order 12345 is on the way"), None);
        assert_eq!(extract_otp("Your code is ready"), None);
        assert_eq!(extract_otp("Call +998901234567 for your code"), None);
    }
}
