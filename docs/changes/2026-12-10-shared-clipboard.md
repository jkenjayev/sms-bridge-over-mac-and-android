# 2026-12-10: Shared clipboard between the Mac and the phone

## What
- **Mac → phone, automatic.** Short text copied on the Mac (up to 100 characters, not blank) is put on the phone's clipboard. The Mac checks its clipboard twice a second (`mac-app/src-tauri/src/clipsync.rs`). A switch **Share copied text** in the Mac sidebar turns this on or off. It is on by default and the choice is saved in `~/Library/Application Support/uz.bellissimo.smsbridge/clipboard_sync`.
- **Phone → Mac, one tap.** Android 10 and later do not let an app read the clipboard from the background, so the phone cannot do this automatically. Two ways to send:
  - The **Send clipboard to Mac** Quick Settings tile. It opens an invisible screen that reads the clipboard, sends it, shows "Sent to Mac" and closes (`ClipboardTileService.kt`, `ClipboardToMacActivity`).
  - **Share → Copy to Mac** for selected text in any app (`ShareToMacActivity`).
  The Mac puts the text on its clipboard and shows a "Copied from phone" notification. The switch does not affect this direction: sending from the phone is always a deliberate tap.
- New message `clipboard_text { text }` in both directions (`crates/bridge-core/src/protocol.rs`, `Protocol.kt`). The rules (100-character limit counted in characters, blank text ignored, no echo) are in `crates/bridge-core/src/clip.rs`, mirrored in `ClipText.kt`. The receiver checks the limit again.
- No echo: every write the Mac app makes to the clipboard (text from the phone, verification codes, clearing a code after 60 s) goes through `ClipSync::write`, which marks it as the app's own, so it is not sent back. The read and the mark happen under one lock.
- Not sent: what was on the Mac clipboard when the app started; copies made while the switch was off (turning it on does not send an old copy); copies made while the phone is offline (not queued).
- Also fixed: Android lint error in `BleLink.kt` that was already there before this change. It compared the API 33 `notifyCharacteristicChanged` result with `BluetoothGatt.GATT_SUCCESS` instead of `BluetoothStatusCodes.SUCCESS`. Both are 0, so behaviour is unchanged.

## Why
Requested: "if the copy [is] less than some length … the data must be sharable both macbook and android". The user chose: tile + Share on the phone, 100 characters, share everything including passwords, on by default with a switch.

## How to test
- `cargo test --workspace` (clip rules and wire format), `cd mac-app/src-tauri && cargo test`, `cd mac-app/ui && node --test`, `cd android && ./gradlew :app:testDebugUnitTest :app:lintDebug` (`ClipTextTest`).
- Real devices: see `docs/testing/real-device-checklist.md`, section 12.

## Security and privacy
- Text travels inside the existing sealed (AES-GCM) frames on Wi-Fi, USB, Bluetooth or the relay. Neither app logs clipboard text.
- **Passwords are shared too** (the user chose this). A password copied from a password manager on the Mac lands on the phone's clipboard, where other apps in front can read it. Android 13+ clears the clipboard after about an hour. To change this later: skip Mac clipboard items marked `org.nspasteboard.ConcealedType` (needs an NSPasteboard call; the Tauri clipboard plugin cannot see pasteboard types).
- **Share target can be called by any app on the phone.** An app could start `ShareToMacActivity` with its own text and replace the Mac clipboard (for example to swap a copied address). The screen flashes, the phone shows "Sent to Mac" and the Mac shows "Copied from phone", so it is not silent. Severity: low. Fix if needed: a confirm step showing the text before sending.
- The Mac clipboard is polled every 0.5 s. That costs little CPU, but clipboard monitor apps can see the reads.

## Limits
- Text only: images and files are not shared.
- Copies made while the phone is offline are dropped, not queued.
- Android 12 and later show "SMS Bridge pasted from your clipboard" when the tile is used. This is expected.

## Rollback
Revert the commit. There is no migration: the prefs file `clipboard_sync` is ignored by older builds.
