//! Shared building blocks for SMS Bridge.
//!
//! Every byte that crosses the network is defined here, so the Mac app and the
//! relay can never drift apart. The Android app re-implements the same format
//! in Kotlin and checks itself against the test vectors in `crypto::tests`.

pub mod b64;
pub mod clip;
pub mod crypto;
pub mod frame;
pub mod link;
pub mod otp;
pub mod protocol;
