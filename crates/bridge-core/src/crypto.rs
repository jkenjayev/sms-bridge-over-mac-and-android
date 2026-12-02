//! End-to-end encryption between the phone and the Mac.
//!
//! * Key agreement: X25519 (Mac key from the QR code, phone key from the pair request).
//! * Key derivation: HKDF-SHA256, salt = one-time pairing token from the QR code.
//! * Encryption: AES-256-GCM, random 96-bit nonce, wire format `nonce || ciphertext || tag`.
//! * Pairing proof: HMAC-SHA256(pairing token, phone public key), so only the device
//!   that actually scanned the QR code can pair. A relay in the middle cannot swap keys.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use rand_core::{OsRng, RngCore};
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroize;

pub const KEY_LEN: usize = 32;
pub const NONCE_LEN: usize = 12;
pub const TAG_LEN: usize = 16;
pub const HKDF_INFO: &[u8] = b"smsbridge v1 session key";

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CryptoError {
    #[error("peer public key produced a weak shared secret")]
    WeakSharedSecret,
    #[error("sealed payload is too short")]
    TooShort,
    #[error("decryption failed")]
    Decrypt,
    #[error("pairing proof does not match")]
    BadProof,
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    OsRng.fill_bytes(&mut out);
    out
}

pub fn generate_secret() -> [u8; KEY_LEN] {
    random_bytes::<KEY_LEN>()
}

pub fn public_from_secret(secret: &[u8; KEY_LEN]) -> [u8; KEY_LEN] {
    PublicKey::from(&StaticSecret::from(*secret)).to_bytes()
}

/// Associated data binds every sealed frame to one pairing.
pub fn aad(pair_id: &str) -> Vec<u8> {
    format!("smsbridge-v1|{pair_id}").into_bytes()
}

pub fn pairing_proof(pairing_token: &[u8], phone_public: &[u8; KEY_LEN]) -> [u8; 32] {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(pairing_token).expect("HMAC accepts any key length");
    mac.update(phone_public);
    mac.finalize().into_bytes().into()
}

pub fn verify_pairing_proof(
    pairing_token: &[u8],
    phone_public: &[u8; KEY_LEN],
    proof: &[u8],
) -> Result<(), CryptoError> {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(pairing_token).expect("HMAC accepts any key length");
    mac.update(phone_public);
    mac.verify_slice(proof).map_err(|_| CryptoError::BadProof)
}

/// Short tag the Mac advertises over mDNS and the phone uses in the LAN URL.
/// Derived from the pairing token so the pair id never appears on the local network.
pub fn lan_tag(pairing_token: &[u8]) -> String {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(pairing_token).expect("HMAC accepts any key length");
    mac.update(b"smsbridge lan tag");
    crate::b64::encode(&mac.finalize().into_bytes()[..12])
}

/// 12-byte tag the phone exposes over Bluetooth LE so the Mac connects only to its own phone.
/// A separate label from `lan_tag`: seeing one never reveals the other.
pub fn ble_tag(pairing_token: &[u8]) -> [u8; 12] {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(pairing_token).expect("HMAC accepts any key length");
    mac.update(b"smsbridge ble tag");
    let mut tag = [0u8; 12];
    tag.copy_from_slice(&mac.finalize().into_bytes()[..12]);
    tag
}

/// Symmetric key shared by one phone and one Mac. Wiped from memory on drop.
pub struct SessionKey([u8; KEY_LEN]);

impl Drop for SessionKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl SessionKey {
    pub fn derive(
        my_secret: &[u8; KEY_LEN],
        peer_public: &[u8; KEY_LEN],
        pairing_token: &[u8],
    ) -> Result<Self, CryptoError> {
        let shared = StaticSecret::from(*my_secret).diffie_hellman(&PublicKey::from(*peer_public));
        if !shared.was_contributory() {
            return Err(CryptoError::WeakSharedSecret);
        }
        let hk = Hkdf::<Sha256>::new(Some(pairing_token), shared.as_bytes());
        let mut okm = [0u8; KEY_LEN];
        hk.expand(HKDF_INFO, &mut okm).expect("32 bytes is a valid HKDF-SHA256 output length");
        Ok(Self(okm))
    }

    pub fn seal(&self, plaintext: &[u8], aad: &[u8]) -> Vec<u8> {
        self.seal_with_nonce(&random_bytes::<NONCE_LEN>(), plaintext, aad)
    }

    /// Fixed-nonce variant, public only so tests can produce stable vectors.
    pub fn seal_with_nonce(&self, nonce: &[u8; NONCE_LEN], plaintext: &[u8], aad: &[u8]) -> Vec<u8> {
        let cipher = Aes256Gcm::new_from_slice(&self.0).expect("key is 32 bytes");
        let ciphertext = cipher
            .encrypt(Nonce::from_slice(nonce), Payload { msg: plaintext, aad })
            .expect("AES-GCM encryption cannot fail for in-memory buffers");
        let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
        out.extend_from_slice(nonce);
        out.extend_from_slice(&ciphertext);
        out
    }

    pub fn open(&self, sealed: &[u8], aad: &[u8]) -> Result<Vec<u8>, CryptoError> {
        if sealed.len() < NONCE_LEN + TAG_LEN {
            return Err(CryptoError::TooShort);
        }
        let (nonce, ciphertext) = sealed.split_at(NONCE_LEN);
        let cipher = Aes256Gcm::new_from_slice(&self.0).expect("key is 32 bytes");
        cipher
            .decrypt(Nonce::from_slice(nonce), Payload { msg: ciphertext, aad })
            .map_err(|_| CryptoError::Decrypt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Fixed inputs shared with android/app/src/test/.../CryptoVectorsTest.kt.
    pub const MAC_SECRET: [u8; 32] = [0x11; 32];
    pub const PHONE_SECRET: [u8; 32] = [0x22; 32];
    pub const TOKEN: [u8; 32] = [0x33; 32];
    pub const NONCE: [u8; 12] = [0x44; 12];
    pub const PAIR_ID: &str = "test-pair";
    pub const PLAINTEXT: &[u8] = b"{\"type\":\"ping\"}";

    #[test]
    fn both_sides_derive_the_same_key() {
        let mac_pub = public_from_secret(&MAC_SECRET);
        let phone_pub = public_from_secret(&PHONE_SECRET);
        let mac_key = SessionKey::derive(&MAC_SECRET, &phone_pub, &TOKEN).unwrap();
        let phone_key = SessionKey::derive(&PHONE_SECRET, &mac_pub, &TOKEN).unwrap();
        let sealed = phone_key.seal(PLAINTEXT, &aad(PAIR_ID));
        assert_eq!(mac_key.open(&sealed, &aad(PAIR_ID)).unwrap(), PLAINTEXT);
    }

    #[test]
    fn tampering_and_wrong_pairing_are_rejected() {
        let phone_pub = public_from_secret(&PHONE_SECRET);
        let key = SessionKey::derive(&MAC_SECRET, &phone_pub, &TOKEN).unwrap();
        let mut sealed = key.seal(PLAINTEXT, &aad(PAIR_ID));
        assert_eq!(key.open(&sealed, &aad("other-pair")), Err(CryptoError::Decrypt));
        let last = sealed.len() - 1;
        sealed[last] ^= 1;
        assert_eq!(key.open(&sealed, &aad(PAIR_ID)), Err(CryptoError::Decrypt));
        assert_eq!(key.open(&[0u8; 10], &aad(PAIR_ID)), Err(CryptoError::TooShort));
    }

    #[test]
    fn all_zero_peer_key_is_rejected() {
        assert!(matches!(
            SessionKey::derive(&MAC_SECRET, &[0u8; 32], &TOKEN),
            Err(CryptoError::WeakSharedSecret)
        ));
    }

    #[test]
    fn pairing_proof_round_trip() {
        let phone_pub = public_from_secret(&PHONE_SECRET);
        let proof = pairing_proof(&TOKEN, &phone_pub);
        assert!(verify_pairing_proof(&TOKEN, &phone_pub, &proof).is_ok());
        assert_eq!(verify_pairing_proof(&[0x99; 32], &phone_pub, &proof), Err(CryptoError::BadProof));
    }

    /// Prints the cross-language vectors. Run with `cargo test -p bridge-core -- --nocapture vectors`.
    #[test]
    fn vectors() {
        let mac_pub = public_from_secret(&MAC_SECRET);
        let phone_pub = public_from_secret(&PHONE_SECRET);
        let key = SessionKey::derive(&MAC_SECRET, &phone_pub, &TOKEN).unwrap();
        let sealed = key.seal_with_nonce(&NONCE, PLAINTEXT, &aad(PAIR_ID));
        let proof = pairing_proof(&TOKEN, &phone_pub);
        println!("MAC_PUBLIC={}", hex::encode(mac_pub));
        println!("PHONE_PUBLIC={}", hex::encode(phone_pub));
        println!("PROOF={}", hex::encode(proof));
        println!("SEALED={}", hex::encode(&sealed));
        println!("LAN_TAG={}", lan_tag(&TOKEN));
        println!("BLE_TAG={}", hex::encode(ble_tag(&TOKEN)));
        assert_eq!(hex::encode(&sealed), EXPECTED_SEALED);
        assert_eq!(hex::encode(proof), EXPECTED_PROOF);
        assert_eq!(lan_tag(&TOKEN), EXPECTED_LAN_TAG);
        assert_eq!(hex::encode(ble_tag(&TOKEN)), EXPECTED_BLE_TAG);
        assert_ne!(ble_tag(&TOKEN)[..], bridge_core_lan_bytes()[..], "tags must differ");
    }

    pub const EXPECTED_PROOF: &str = "a8dba23a59315a56169c2b651b48a146cbfa7440b91013b5a048e09515de30ea";
    pub const EXPECTED_BLE_TAG: &str = "cd023b6aebcc030a0c19dd3d";
    fn bridge_core_lan_bytes() -> Vec<u8> {
        crate::b64::decode(&lan_tag(&TOKEN)).unwrap()
    }
    pub const EXPECTED_LAN_TAG: &str = "l7TKcD-6jkYi3dKb";
    pub const EXPECTED_SEALED: &str = "44444444444444444444444406b3e4ded1005570dd47c6d8140e9e4b4968eaa807356dd03319e857eff0ba";
}
