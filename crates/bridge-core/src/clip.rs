//! Shared clipboard: short text copied on one device lands on the other device's clipboard.
//!
//! Only short text is shared: codes, numbers, links, a few words. The Android app applies the
//! same limit (`ClipText.kt`). Clipboard text is never logged by either app.

/// Longest text, in characters, that is shared. Longer copies stay on their own device.
pub const MAX_CLIP_CHARS: usize = 100;

/// The text to share, or `None` when it stays on this device: empty, only whitespace, or too long.
pub fn shareable(text: &str) -> Option<&str> {
    if text.trim().is_empty() || text.chars().count() > MAX_CLIP_CHARS {
        None
    } else {
        Some(text)
    }
}

/// Watches readings of this device's clipboard and picks out the new copies to share.
///
/// * The first reading is only remembered: what was on the clipboard before the app started
///   is not sent.
/// * Text the app put there itself (from the phone, or a code it copied) is not sent back.
///   Call [`ClipWatch::note_own_write`] together with the write, under the same lock as the
///   readings, so a reading can never fall between the two.
#[derive(Debug, Default)]
pub struct ClipWatch {
    last: Option<String>,
    primed: bool,
}

impl ClipWatch {
    pub fn new() -> Self {
        Self::default()
    }

    /// `current` is the clipboard's text now (empty when it holds no text). Returns the text to
    /// send, if this reading is a new copy that should be shared.
    pub fn observe(&mut self, current: &str) -> Option<String> {
        if self.primed && self.last.as_deref() == Some(current) {
            return None;
        }
        let first = !self.primed;
        self.primed = true;
        self.last = Some(current.to_owned());
        if first {
            return None;
        }
        shareable(current).map(str::to_owned)
    }

    /// The app wrote `text` to the clipboard; the next reading of it is not a new copy.
    pub fn note_own_write(&mut self, text: &str) {
        self.primed = true;
        self.last = Some(text.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_short_non_blank_text_is_shared() {
        assert_eq!(shareable("123456"), Some("123456"));
        assert_eq!(shareable(" spaced "), Some(" spaced "));
        assert_eq!(shareable(""), None);
        assert_eq!(shareable(" \n\t"), None);
        let limit = "a".repeat(MAX_CLIP_CHARS);
        assert_eq!(shareable(&limit), Some(limit.as_str()));
        assert_eq!(shareable(&"a".repeat(MAX_CLIP_CHARS + 1)), None);
    }

    #[test]
    fn limit_counts_characters_not_bytes() {
        // 100 Cyrillic letters are 200 bytes in UTF-8 but still within the limit.
        let cyrillic = "д".repeat(MAX_CLIP_CHARS);
        assert_eq!(shareable(&cyrillic), Some(cyrillic.as_str()));
    }

    #[test]
    fn first_reading_is_not_sent() {
        let mut watch = ClipWatch::new();
        assert_eq!(watch.observe("old copy"), None);
        assert_eq!(watch.observe("old copy"), None);
        assert_eq!(watch.observe("new copy"), Some("new copy".into()));
    }

    #[test]
    fn each_copy_is_sent_once() {
        let mut watch = ClipWatch::new();
        watch.observe("");
        assert_eq!(watch.observe("one"), Some("one".into()));
        assert_eq!(watch.observe("one"), None);
        assert_eq!(watch.observe("two"), Some("two".into()));
        // Copying the first text again is a new copy.
        assert_eq!(watch.observe("one"), Some("one".into()));
    }

    #[test]
    fn own_writes_are_not_sent_back() {
        let mut watch = ClipWatch::new();
        watch.observe("");
        watch.note_own_write("from phone");
        assert_eq!(watch.observe("from phone"), None);
        assert_eq!(watch.observe("typed on mac"), Some("typed on mac".into()));
    }

    #[test]
    fn own_write_before_the_first_reading_primes_the_watch() {
        let mut watch = ClipWatch::new();
        watch.note_own_write("482913");
        assert_eq!(watch.observe("482913"), None);
        assert_eq!(watch.observe("next"), Some("next".into()));
    }

    #[test]
    fn long_or_blank_copies_are_remembered_but_not_sent() {
        let mut watch = ClipWatch::new();
        watch.observe("");
        let long = "x".repeat(MAX_CLIP_CHARS + 1);
        assert_eq!(watch.observe(&long), None);
        assert_eq!(watch.observe("   "), None);
        assert_eq!(watch.observe("short"), Some("short".into()));
    }
}
