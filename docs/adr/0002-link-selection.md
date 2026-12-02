# ADR 0002: Selectable link, Bluetooth LE and automatic USB

Date: 2026-12-02. Status: accepted.

## Context
Users want to choose how the phone reaches the Mac: Wi-Fi, USB or Bluetooth, and still have it work when the chosen link fails.

## Decision
- **Selection on both sides, fallback kept.** Each app stores its own choice. The chosen link is preferred; the others are a fallback; the relay is last and is not user-selectable (it is an internet fallback, not a local link). Rejected: strict single link with no fallback, which leaves the user with silence when, for example, the cable is unplugged.
- **Bluetooth LE, phone as peripheral, Mac as central.** macOS cannot act as a classic Bluetooth serial server through ordinary APIs; CoreBluetooth is central-friendly. Rejected: classic RFCOMM. Frames up to 64 KB are chunked with a one-byte header; GATT keeps order, so no sequence numbers.
- **Bluetooth tried only when selected on the phone.** It waits for the Mac, so as a fallback it would keep advertising each cycle and needs a permission that may be missing. Wi-Fi and USB fail fast, so they are always valid fallbacks.
- **USB: the Mac runs `adb reverse`.** The phone code is unchanged (it already dials 127.0.0.1:48484). The Mac tells USB apart from Wi-Fi by the connection coming from loopback. adb is looked up in Homebrew and Android SDK locations; it is not bundled. Rejected: Android accessory mode (needs a native USB stack on the Mac and a new protocol).
- **New dependencies:** `btleplug` (CoreBluetooth central, Rust), `uuid` (its API type), tokio `process` feature (to run adb).
- **Separate BLE tag** (`HMAC(token, "smsbridge ble tag")`), so the Wi-Fi tag is never exposed over radio.

## Consequences
- Bluetooth throughput is low; large SMS bursts take longer. Fine for text.
- USB still needs developer mode on the phone.
- Hardened-runtime Mac builds need the Bluetooth entitlement; the release script and config provide it.
- The BLE and adb paths need on-device verification; unit tests cover the pure logic only.
