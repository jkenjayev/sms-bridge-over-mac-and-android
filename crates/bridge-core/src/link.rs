//! Link selection and the Bluetooth LE transport format.
//!
//! The user picks exactly one link between the phone and the Mac. Both apps only use the
//! selected link, so there is never a silent fallback to another one.
//!
//! BLE moves small packets (a few hundred bytes), but a frame can be up to `MAX_FRAME_LEN`.
//! Frames are therefore split into chunks with a one-byte header and reassembled on the other side.
//! GATT delivers writes and notifications in order, so no sequence numbers are needed.

use crate::frame::MAX_FRAME_LEN;

/// The ways the phone can reach the Mac. Exactly one is active at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LinkMode {
    Wifi,
    Usb,
    Bluetooth,
    Relay,
}

impl LinkMode {
    pub const ALL: [LinkMode; 4] = [LinkMode::Wifi, LinkMode::Usb, LinkMode::Bluetooth, LinkMode::Relay];

    pub fn as_str(self) -> &'static str {
        match self {
            LinkMode::Wifi => "wifi",
            LinkMode::Usb => "usb",
            LinkMode::Bluetooth => "bluetooth",
            LinkMode::Relay => "relay",
        }
    }

    pub fn parse(s: &str) -> Option<LinkMode> {
        LinkMode::ALL.into_iter().find(|m| m.as_str() == s)
    }
}

impl Default for LinkMode {
    fn default() -> Self {
        LinkMode::Wifi
    }
}

/// Shortest wait before reconnecting after a failed attempt.
pub const RECONNECT_MIN_MS: u64 = 1_000;
/// Longest wait. Kept short so the link comes back quickly once the network does;
/// network-change events wake both apps sooner anyway.
pub const RECONNECT_MAX_MS: u64 = 15_000;

/// How long to wait after `failures` failed attempts in a row (0 = first failure).
/// Doubles from [`RECONNECT_MIN_MS`] up to [`RECONNECT_MAX_MS`], plus up to 25% jitter
/// (`jitter_permille` in 0..=1000) so retries don't fall into lockstep. Mirrored on Android.
pub fn reconnect_delay_ms(failures: u32, jitter_permille: u16) -> u64 {
    let base = RECONNECT_MIN_MS.saturating_mul(1u64 << failures.min(16)).min(RECONNECT_MAX_MS);
    base + base * u64::from(jitter_permille.min(1000)) / 4000
}

/// GATT service the phone advertises (phone = peripheral, Mac = central).
pub const BLE_SERVICE_UUID: &str = "5b7d0001-9c1e-4a52-8f3a-6d2b0c0e5a10";
/// Mac writes frames here (write with response).
pub const BLE_RX_CHAR_UUID: &str = "5b7d0002-9c1e-4a52-8f3a-6d2b0c0e5a10";
/// Phone sends frames here (notify).
pub const BLE_TX_CHAR_UUID: &str = "5b7d0003-9c1e-4a52-8f3a-6d2b0c0e5a10";
/// Readable 12-byte tag (`crypto::ble_tag`) so the Mac connects only to its own phone.
pub const BLE_TAG_CHAR_UUID: &str = "5b7d0004-9c1e-4a52-8f3a-6d2b0c0e5a10";

/// Largest ATT payload we assume before an MTU is negotiated (23 - 3 bytes of ATT header).
pub const BLE_MIN_PAYLOAD: usize = 20;

const FLAG_START: u8 = 0b01;
const FLAG_END: u8 = 0b10;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ChunkError {
    #[error("chunk size must be at least 2 bytes")]
    ChunkTooSmall,
    #[error("empty chunk")]
    Empty,
    #[error("chunk without a start")]
    NoStart,
    #[error("frame larger than the allowed maximum")]
    TooLarge,
    #[error("unknown chunk flags")]
    BadFlags,
}

/// Splits `frame` into chunks of at most `max_chunk` bytes each (header included).
pub fn split(frame: &[u8], max_chunk: usize) -> Result<Vec<Vec<u8>>, ChunkError> {
    if max_chunk < 2 {
        return Err(ChunkError::ChunkTooSmall);
    }
    if frame.len() > MAX_FRAME_LEN {
        return Err(ChunkError::TooLarge);
    }
    let body = max_chunk - 1;
    if frame.is_empty() {
        return Ok(vec![vec![FLAG_START | FLAG_END]]);
    }
    let count = frame.len().div_ceil(body);
    Ok(frame
        .chunks(body)
        .enumerate()
        .map(|(i, part)| {
            let mut flags = 0;
            if i == 0 {
                flags |= FLAG_START;
            }
            if i + 1 == count {
                flags |= FLAG_END;
            }
            let mut chunk = Vec::with_capacity(part.len() + 1);
            chunk.push(flags);
            chunk.extend_from_slice(part);
            chunk
        })
        .collect())
}

/// Puts chunks back together. Any error drops the partial frame; the next START begins afresh.
#[derive(Default)]
pub struct Reassembler {
    buf: Option<Vec<u8>>,
}

impl Reassembler {
    pub fn push(&mut self, chunk: &[u8]) -> Result<Option<Vec<u8>>, ChunkError> {
        let (&flags, body) = chunk.split_first().ok_or(ChunkError::Empty)?;
        if flags & !(FLAG_START | FLAG_END) != 0 {
            self.buf = None;
            return Err(ChunkError::BadFlags);
        }
        if flags & FLAG_START != 0 {
            self.buf = Some(Vec::new());
        }
        let Some(buf) = self.buf.as_mut() else {
            return Err(ChunkError::NoStart);
        };
        if buf.len() + body.len() > MAX_FRAME_LEN {
            self.buf = None;
            return Err(ChunkError::TooLarge);
        }
        buf.extend_from_slice(body);
        if flags & FLAG_END != 0 {
            Ok(self.buf.take())
        } else {
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(frame: &[u8], max_chunk: usize) -> Vec<u8> {
        let mut r = Reassembler::default();
        let mut out = None;
        for chunk in split(frame, max_chunk).unwrap() {
            assert!(chunk.len() <= max_chunk);
            out = r.push(&chunk).unwrap();
        }
        out.expect("frame completed")
    }

    #[test]
    fn mode_names_roundtrip() {
        for m in LinkMode::ALL {
            assert_eq!(LinkMode::parse(m.as_str()), Some(m));
        }
        assert_eq!(LinkMode::parse("carrier-pigeon"), None);
        assert_eq!(LinkMode::default(), LinkMode::Wifi);
    }

    #[test]
    fn reconnect_delay_doubles_caps_and_jitters() {
        assert_eq!(reconnect_delay_ms(0, 0), 1_000);
        assert_eq!(reconnect_delay_ms(1, 0), 2_000);
        assert_eq!(reconnect_delay_ms(3, 0), 8_000);
        assert_eq!(reconnect_delay_ms(4, 0), RECONNECT_MAX_MS);
        assert_eq!(reconnect_delay_ms(u32::MAX, 0), RECONNECT_MAX_MS);
        assert_eq!(reconnect_delay_ms(0, 1000), 1_250);
        assert_eq!(reconnect_delay_ms(9, 1000), RECONNECT_MAX_MS + RECONNECT_MAX_MS / 4);
        assert_eq!(reconnect_delay_ms(0, 60_000), 1_250, "jitter is clamped");
    }

    #[test]
    fn small_and_large_frames_roundtrip() {
        assert_eq!(roundtrip(b"x", 20), b"x");
        let big: Vec<u8> = (0..MAX_FRAME_LEN).map(|i| (i % 251) as u8).collect();
        assert_eq!(roundtrip(&big, BLE_MIN_PAYLOAD), big);
        assert_eq!(roundtrip(&big, 512), big);
        assert_eq!(roundtrip(&[], 20), Vec::<u8>::new());
    }

    #[test]
    fn exact_multiple_of_body_size() {
        let frame = vec![7u8; 19 * 3];
        assert_eq!(split(&frame, 20).unwrap().len(), 3);
        assert_eq!(roundtrip(&frame, 20), frame);
    }

    #[test]
    fn split_rejects_bad_input() {
        assert_eq!(split(b"abc", 1), Err(ChunkError::ChunkTooSmall));
        assert_eq!(split(&vec![0; MAX_FRAME_LEN + 1], 20), Err(ChunkError::TooLarge));
    }

    #[test]
    fn middle_chunk_without_start_is_rejected() {
        let mut r = Reassembler::default();
        assert_eq!(r.push(&[0, 1, 2]), Err(ChunkError::NoStart));
        assert_eq!(r.push(&[]), Err(ChunkError::Empty));
    }

    #[test]
    fn new_start_discards_partial_frame() {
        let mut r = Reassembler::default();
        assert_eq!(r.push(&[FLAG_START, 1, 1]), Ok(None));
        assert_eq!(r.push(&[FLAG_START | FLAG_END, 9]), Ok(Some(vec![9])));
    }

    #[test]
    fn oversize_and_bad_flags_drop_the_frame() {
        let mut r = Reassembler::default();
        let mut chunk = vec![FLAG_START];
        chunk.extend(vec![0u8; MAX_FRAME_LEN]);
        assert_eq!(r.push(&chunk), Ok(None));
        assert_eq!(r.push(&[0, 1]), Err(ChunkError::TooLarge));
        assert_eq!(r.push(&[0, 1]), Err(ChunkError::NoStart));
        assert_eq!(r.push(&[0b100, 1]), Err(ChunkError::BadFlags));
    }
}
