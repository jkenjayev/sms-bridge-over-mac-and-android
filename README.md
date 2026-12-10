# SMS Bridge

Read and answer your Android phone's SMS from your Mac, close to how iPhone Text Message Forwarding works.

```
 Android phone                         Mac (menu bar app)
 ┌──────────────┐   Wi-Fi (mDNS, ws)   ┌──────────────────┐
 │ SMS receiver │ ───────────────────▶ │ LAN server       │
 │ Bridge svc   │ ◀─────────────────── │ notifications    │
 │ SmsManager   │                      │ reply, OTP copy  │
 └──────┬───────┘                      └────────┬─────────┘
        │        wss (fallback)                 │
        └────────────▶  Relay (Rust)  ◀─────────┘
                    forwards ciphertext only
```

Every message is end-to-end encrypted (X25519 + HKDF-SHA256 + AES-256-GCM). The relay and the local network only ever see ciphertext. Pairing is a one-time QR code scanned by the phone.

## Repository layout

| Path | What it is |
|---|---|
| `crates/bridge-core` | Rust: wire format, crypto, OTP detection. Single source of truth. |
| `crates/relay` | Rust: blind WebSocket relay (axum). |
| `mac-app` | Tauri 2 app: Rust back end in `src-tauri`, plain HTML/CSS/JS UI in `ui`. |
| `android` | Kotlin app: SMS receiver, foreground service, QR pairing. |
| `deploy` | Dockerfile and Caddyfile for the relay. |
| `docs` | Architecture decision and change notes. |

## Build and run

Relay (optional, only needed when the phone is not on the Mac's Wi-Fi):

```bash
cargo test                       # bridge-core + relay tests
cargo run -p relay               # listens on 127.0.0.1:8080; set RELAY_BIND to change
```

In production run it behind TLS (`deploy/Caddyfile`) so clients use `wss://`.

Mac app (on macOS, needs Rust and Xcode command line tools):

```bash
cargo install tauri-cli --version "^2"
cd mac-app/src-tauri
cargo tauri icon icons/icon.png  # generates .icns and other sizes from the placeholder
cargo tauri dev                  # or: cargo tauri build
```

Android app: open `android/` in Android Studio (it creates the Gradle wrapper), then run on a device. Unit test: `./gradlew :app:testDebugUnitTest`.

## Choosing the connection

Both apps have a Wi-Fi / USB / Bluetooth selector; pick the same one on each. The chosen link is used first, the others act as a fallback, and the relay (if set) is last.

- **Wi-Fi**: same network, no setup.
- **USB**: install adb (`brew install --cask android-platform-tools`), enable USB debugging on the phone and plug it in. The Mac app runs `adb reverse` for you.
- **Bluetooth**: allow the Bluetooth permission on the phone, and on the Mac when macOS asks.

## Releasing the Mac app

Downloaded builds only open without a warning when signed with a Developer ID and notarized. See `scripts/release-mac.sh` and `docs/changes/2026-12-02-mac-install-signing.md`.

## Pairing

1. Mac: open SMS Bridge, optionally enter the relay address, click "Show pairing code".
2. Phone: grant permissions, tap "Pair with Mac", scan the code.
3. The phone shows "Connected to <Mac>" and new SMS appear on the Mac.

Sideloaded APK on Android 13+: if the SMS permission is greyed out, open App info, tap ⋮, choose "Allow restricted settings". Set Battery to "Unrestricted" so Android doesn't stop the service.

## Security model

- Keys: Mac pairing secret in the macOS Keychain; phone pairing secret encrypted with a non-exportable Android Keystore key; app backups disabled.
- Only the device holding the QR code can pair (HMAC proof over the one-time token). Codes expire after 10 minutes and work once.
- Frames are bound to the pairing (AES-GCM associated data), deduplicated by id and dropped if older than 24 hours.
- Message text is rendered with `textContent` only; the Mac UI has a strict CSP and no network access.
- Verification codes are auto-copied on arrival and cleared from the clipboard after 60 seconds. Clipboard history apps and Apple Universal Clipboard can still capture them in that window; turn off Handoff or exclude SMS Bridge in those apps if that matters.
- Shared clipboard: short copies (up to 100 characters) go from the Mac to the phone automatically while **Share copied text** is on, passwords included; from the phone only when you tap the tile or Share. See `docs/adr/0004-shared-clipboard.md`.
- Nothing logs message bodies, phone numbers, codes or clipboard text. Messages on the Mac live in memory only.
