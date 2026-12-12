# Changelog

## [Unreleased]

### Changed
- Connection: the phone opens all usable links at once and keeps the best, remembers the Mac's last Wi-Fi address, reacts to Wi-Fi changes at once, retries within 15 s instead of 60 s, and moves to a better link without dropping the current one. The Mac notices a vanished phone after 35 s instead of 90 s. See `docs/changes/2026-12-12-connection-reliability.md` and `docs/adr/0005-link-racing-and-acks.md`.

### Added
- Connection and pairing progress on both apps: spinners while connecting or pairing, "Next try in 5 s" and **Try now** on the phone, a pairing countdown and "Phone found. Finishing pairing…" on the Mac, and a status dot on the Mac's menu bar icon. See `docs/changes/2026-12-12-connection-progress-ux.md`.

### Fixed
- Mac no longer keeps a dead Bluetooth link after the phone app restarts: it pings every 10 s and drops a phone that is silent for 35 s, like Wi-Fi and USB.
- Unpaired Mac now answers "not found", so the phone says at once that the Mac doesn't know it (it waited 3 minutes). With Bluetooth selected, the phone uses the first open link at once and moves to Bluetooth when it connects (it waited 10 s). Only one Bluetooth session at a time on the phone, and the Mac retries instead of reporting "paired with a different Mac" when it briefly sees two. See the follow-up in `docs/changes/2026-12-12-connection-reliability.md`.
- SMS could be lost when the link dropped right after sending. Incoming SMS, send results and SMS sent from the Mac are now acknowledged and resent until confirmed; an SMS from the Mac that is not confirmed within 2 minutes shows as failed. New message `ack`. Update both apps together.

### Added
- Shared clipboard: short text (up to 100 characters) copied on the Mac goes to the phone's clipboard automatically (switch in the Mac sidebar). On the phone, the "Send clipboard to Mac" Quick Settings tile or Share → "Copy to Mac" sends text to the Mac's clipboard. See `docs/changes/2026-12-10-shared-clipboard.md` and `docs/adr/0004-shared-clipboard.md`.
- Mac: incoming calls ring with a real tune (macOS "Opening" ringtone, falls back to a short beep) that stops as soon as the call is answered or ends. See `docs/changes/2026-12-07-ring-tune.md`.
- Mac: call audio on the Mac over Bluetooth hands-free (talk and listen on the Mac, move the voice between Mac and phone). See `docs/changes/2026-12-03-call-audio-on-mac.md`.
- Intel (x86_64) Mac build and `MAC_TARGET` option in `scripts/release-mac.sh` (see `docs/changes/2026-12-02-intel-mac-build.md`).
- Mac: FaceTime-style incoming call banner (top right, Answer and Decline) with a repeating ring.
- Call control: incoming calls show on the Mac with Answer, Decline and Hang up, and the Mac can dial from the phone. The voice stays on the phone.
- Mac: web links in messages are clickable and open in the default browser (http/https only, validated in Rust).
- Choose the connection in both apps: Wi-Fi, USB or Bluetooth. The chosen link is used first, the others are a fallback, and the relay is last.
- Bluetooth LE link (phone advertises, Mac connects) with chunked frames.
- The Mac app sets up the USB link itself (`adb reverse`) and tells the user what is missing.
- Mac status shows the real link (Wi-Fi, USB, Bluetooth, relay) and a hint for the selected one.
- Mac: latest verification code banner with one-click copy; redesigned pairing and conversation screens.
- Mac release configuration and `scripts/release-mac.sh` for Developer ID signing and notarization.
- Android app can connect to the Mac over a USB cable (`adb reverse tcp:48484 tcp:48484`), tried after Wi-Fi and before the relay.

### Fixed
- Android: Bluetooth notify result compared with the right constant (`BluetoothStatusCodes.SUCCESS`); lint passes again. No behaviour change.
- Mac call audio: hands-free and voice-channel failures are now shown with the macOS code, and helper state changes are logged (no numbers or names). See `docs/changes/2026-12-07-voice-diagnostics.md`.
- Mac Bluetooth link: the hint now says why the phone is not connecting (no phone found, paired with a different Mac, different app version, connection failed) and a failed connection is retried within the scan round. See `docs/changes/2026-12-07-ble-link-diagnostics.md`.
- Mac call audio: the voice is pulled to the Mac automatically after answering, a manual Move to Mac/phone sticks for the call, the microphone is requested during setup, and the Answer button warns when the Mac cannot take the voice. See `docs/changes/2026-12-07-call-audio-reliability.md`.
- Mac: **Unpair** did nothing because the webview can't show `window.confirm`. It now uses an in-app dialog and shows errors inline.

### Changed
- Mac: Unpair is a soft rose pill with a hover animation.
- Android app explains when the Mac can't be reached (not found for 3 minutes, pairing unfinished for 2 minutes, or Mac doesn't recognise the phone) and relabels the pair button "Re-pair with Mac".

## [0.2.0] - 2026-12-01

### Changed
- Mac app copies a verification code to the clipboard as soon as it arrives and shows "Code 123456 copied". The clipboard is cleared 60 seconds later unless you copied something else meanwhile.
- Codes older than 5 minutes (for example, delivered late after the phone was offline) are not auto-copied, so they can't overwrite your clipboard.

## [0.1.0] - 2026-12-01

### Added
- `bridge-core`: frame format, X25519/HKDF/AES-256-GCM crypto, pairing proof, LAN tag, OTP detection (EN/UZ/RU).
- `relay`: blind WebSocket relay with room, size, rate and idle limits.
- Mac app (Tauri 2): QR pairing, Wi-Fi server with mDNS, relay fallback, conversations, replies, notifications, one-click code copy, menu bar item.
- Android app: SMS receiver, remoteMessaging foreground service, Wi-Fi-first connection with relay fallback, contact names, delivery results for replies.
