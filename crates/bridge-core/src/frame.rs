//! Binary WebSocket frames. First byte is the kind, the rest is the body.
//!
//! * `0x01` pair request: plaintext JSON, the only unencrypted frame (it carries public data only).
//! * `0x02` sealed: `nonce || AES-GCM ciphertext` of an [`crate::protocol::Envelope`] in JSON.

use crate::protocol::PairRequest;

pub const KIND_PAIR_REQUEST: u8 = 0x01;
pub const KIND_SEALED: u8 = 0x02;
/// Hard ceiling for any frame, enforced by the relay and both clients.
pub const MAX_FRAME_LEN: usize = 64 * 1024;

#[derive(Debug, PartialEq)]
pub enum Frame {
    PairRequest(PairRequest),
    Sealed(Vec<u8>),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum FrameError {
    #[error("empty frame")]
    Empty,
    #[error("frame exceeds {MAX_FRAME_LEN} bytes")]
    TooLarge,
    #[error("unknown frame kind {0:#04x}")]
    UnknownKind(u8),
    #[error("malformed pair request")]
    BadPairRequest,
}

impl Frame {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Frame::PairRequest(req) => {
                let mut out = vec![KIND_PAIR_REQUEST];
                out.extend(serde_json::to_vec(req).expect("pair request always serializes"));
                out
            }
            Frame::Sealed(body) => {
                let mut out = Vec::with_capacity(1 + body.len());
                out.push(KIND_SEALED);
                out.extend_from_slice(body);
                out
            }
        }
    }

    pub fn decode(bytes: &[u8]) -> Result<Frame, FrameError> {
        if bytes.len() > MAX_FRAME_LEN {
            return Err(FrameError::TooLarge);
        }
        let (&kind, body) = bytes.split_first().ok_or(FrameError::Empty)?;
        match kind {
            KIND_PAIR_REQUEST => serde_json::from_slice(body)
                .map(Frame::PairRequest)
                .map_err(|_| FrameError::BadPairRequest),
            KIND_SEALED => Ok(Frame::Sealed(body.to_vec())),
            other => Err(FrameError::UnknownKind(other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_rejections() {
        let sealed = Frame::Sealed(vec![1, 2, 3]);
        assert_eq!(Frame::decode(&sealed.encode()).unwrap(), sealed);
        let pair = Frame::PairRequest(PairRequest {
            phone_pub: "a".into(),
            device_name: "Pixel".into(),
            proof: "b".into(),
        });
        assert_eq!(Frame::decode(&pair.encode()).unwrap(), pair);
        assert_eq!(Frame::decode(&[]), Err(FrameError::Empty));
        assert_eq!(Frame::decode(&[0x7f]), Err(FrameError::UnknownKind(0x7f)));
        assert_eq!(Frame::decode(&[KIND_PAIR_REQUEST, b'{']), Err(FrameError::BadPairRequest));
        assert_eq!(Frame::decode(&vec![KIND_SEALED; MAX_FRAME_LEN + 1]), Err(FrameError::TooLarge));
    }
}
