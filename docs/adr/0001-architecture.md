# ADR 0001: SMS Bridge architecture

Date: 2026-12-01. Status: accepted.

## Context
Android has no built-in SMS sync with macOS. The goal is an iPhone-like experience: receive, reply, contact names and one-click OTP copy, working on the same Wi-Fi and from anywhere.

## Decision
- **Transport**: WebSocket everywhere. The Mac runs a LAN server advertised over mDNS; the phone connects to it first and falls back to a self-hosted relay. One protocol for both paths.
- **Encryption**: end-to-end between phone and Mac (X25519, HKDF-SHA256 with the QR token as salt, AES-256-GCM). The relay is blind and keyless. AES-GCM was chosen over ChaCha20-Poly1305 because it is available in every Android JCA provider without extra libraries.
- **Pairing**: QR code from the Mac carries its public key and a one-time token. The phone proves possession of the token with an HMAC, which prevents a relay from substituting keys.
- **Mac client**: Tauri 2 (Rust back end, small HTML UI) to share `bridge-core` with the relay.
- **Android**: Kotlin, `remoteMessaging` foreground service (the type Android defines for continuing texts on another device).

## Consequences
- The phone must stay online; Android battery management can still pause it.
- Google Play requires SMS-permission approval; the first version is sideloaded.
- LAN traffic is `ws://` (no certificate for a bare IP). Content is still encrypted; metadata (timing, sizes) is visible on the local network.
