# ADR 0003: Call audio on the Mac through Bluetooth hands-free

Date: 2026-12-03. Status: **failed real-device test on 2026-12-07 (see Result)**; do not build more on it until the open test below is done.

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

## Result (2026-12-07, real device)
Mac (Apple silicon, macOS 27) and Samsung Galaxy A23 (Android 14), phone paired in System Settings:
- Hands-free service-level connection works: the system log shows `rfcomm connected:1`, the app shows Ready and the call control works.
- Opening the voice channel from the Mac fails every time: `Failed to open SCO connection`, delegate status `-536870201` = `kIOReturnUnsupported`. No audio device is created.
- Android never opened the voice channel itself after the call was answered from the Mac.
- Not yet tried: the phone starting the voice channel (pick the Mac as the audio output on the phone's call screen). If that also fails, Option 2 is dead on this macOS.

## Alternatives if Option 2 stays dead
- Headset paired to the phone (for example the WH-1000XM4), call control from the Mac: works today, no code.
- Forward the cell number to a SIP account and use a Mac softphone: rejected earlier by the product owner, to be reopened.
- Windows or Linux PC (or a Windows VM with a USB Bluetooth adapter) with Phone Link or oFono: supports the hands-free role.
