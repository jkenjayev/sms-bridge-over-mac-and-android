# 2026-12-02: Choose the link (Wi-Fi, USB or Bluetooth)

## What
- Both apps let the user pick exactly one preferred link: **Wi-Fi**, **USB** or **Bluetooth**. The phone has a three-button selector on its main screen, the Mac has the same in the sidebar and on the pairing screen. Pick the same link on both.
- The selected link is tried first. If it fails, the others are used as a fallback (Wi-Fi, USB), and the relay last if one is configured. Bluetooth is only attempted when selected (see ADR 0002).
- **USB**: the Mac app now runs `adb reverse tcp:48484 tcp:48484` itself every 4 s while USB is selected, for each authorised phone. If adb is missing or the phone isn't authorised, the Mac shows what to do.
- **Bluetooth LE**: new. The phone advertises a GATT service and the Mac connects as central. Frames are split into chunks (`bridge-core/src/link.rs`, `BleChunks.kt`).
- Mac status shows the real link in use (`wifi`, `usb`, `bluetooth`, `relay`) and a hint for the selected link.
- Mac UI redesign: pairing card, link picker, avatars, and a **latest verification code** banner with one-click copy. Codes are still auto-copied on arrival and cleared after 60 s.
- Install: hardened runtime, entitlements, Bluetooth/local-network usage strings and `scripts/release-mac.sh` for Developer ID signing + notarization.

## Why
The phone could only reach the Mac over Wi-Fi, with USB as a manual developer trick and no Bluetooth. Users need to choose how to connect.

## How to test
- `cargo test` (root), `cd mac-app/src-tauri && cargo test`, `cd android && ./gradlew :app:testDebugUnitTest`.
- Wi-Fi: both on the same network, pick Wi-Fi on both, pair, send a text to the phone.
- USB: `brew install --cask android-platform-tools`, enable USB debugging, plug in, pick USB on both. Mac hint disappears and the status says "Connected over USB". Turn Wi-Fi off on the phone to prove it.
- Bluetooth: pick Bluetooth on both, allow the Bluetooth permission on each. Status says "Connected over Bluetooth".
- **Not verified**: the Bluetooth and `adb reverse` flows have only been compiled and unit-tested (chunking, tag, parsing, link ordering). They need a real phone and Mac.

## Limits
- Mac to phone writes use 180-byte chunks; if a phone negotiates a very small ATT size, writes may be refused. Raise or lower `WRITE_CHUNK` in `ble.rs`.
- Android may stop BLE advertising when the phone is deeply idle; keep Battery set to Unrestricted.
- USB still needs USB debugging. The Mac does not bundle adb.
- The Mac and phone selections are independent; if they differ, the fallback usually still connects, and the hint says what is missing.

## Security
Frames stay end-to-end encrypted on every link. The Bluetooth tag is an HMAC of the pairing token with its own label (`smsbridge ble tag`), different from the Wi-Fi tag. A stray device that connects can only waste airtime. The adb serial is validated before use and adb runs without a shell.

## Rollback
Revert the commit. Stored data is unaffected; the Mac keeps its choice in `~/Library/Application Support/uz.bellissimo.smsbridge/link_mode`, which can be deleted.
