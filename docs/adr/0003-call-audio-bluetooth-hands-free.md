# ADR 0003: Call audio on the Mac through Bluetooth hands-free

Date: 2026-12-03. Status: accepted, pending real-device proof.

## Context
Users want to hear and speak on phone calls from the Mac. Requirement: no softphone, SIP or server; only the existing Wi-Fi, USB and Bluetooth links.

## Options
1. Capture call audio in the Android app and stream it over our link. Not possible: Android blocks call-audio capture (`CAPTURE_AUDIO_OUTPUT`, voice-call sources) for normal apps.
2. Mac acts as a Bluetooth hands-free unit (HFP), like a car kit. Android routes call audio natively. macOS has `IOBluetoothHandsFreeDevice` (since 10.7, still in the macOS 27 SDK).
3. Softphone / SIP. Rejected by the product owner.

## Decision
Option 2, in a small Swift helper bundled with the app (IOBluetooth and AVAudioEngine are far simpler from Swift than from Rust), driven by the Rust app over a JSON-lines pipe.

## Consequences
- Voice uses classic Bluetooth, separate from the BLE text link; the phone must be within Bluetooth range for calls on the Mac.
- Depends on an old Apple API that could change or be removed; the feature can be turned off per user ("Turn off") and the rest of the app does not depend on it.
- Audio quality is Bluetooth telephony quality (narrowband or wideband).
