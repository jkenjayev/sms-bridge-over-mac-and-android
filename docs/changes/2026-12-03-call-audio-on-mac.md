# Call audio on the Mac (Bluetooth hands-free)

## What
The Mac can now carry the voice of phone calls, like a Bluetooth headset or car kit:
- New Swift helper `mac-app/voice-helper` (bundled as `Contents/MacOS/voice-helper`). It uses Apple's `IOBluetoothHandsFreeDevice` so the Mac connects to the paired phone as a hands-free device. Android then routes call audio to the Mac over classic Bluetooth (HFP/SCO).
- When the voice channel opens, the helper plays the caller on the Mac's speakers and sends the Mac's microphone to the call (Apple voice processing for echo cancellation).
- Mac UI: sidebar section "Calls on this Mac" (Find phone, Use for calls, Turn off, "Calls on Mac" / "Calls on phone"). Main call banner gets "Move to Mac" / "Move to phone" during a call. The FaceTime-style banner says where the voice will be.
- Choice (Bluetooth address and preference) saved in `~/Library/Application Support/uz.bellissimo.smsbridge/voice.json`. Not secret.
- `build.rs` compiles the helper as a universal binary on every build. `tauri.conf.json` declares it as `externalBin`.
- Info.plist: `NSMicrophoneUsageDescription`. Entitlements: `com.apple.security.device.audio-input`.

No softphone, no SIP, no server. Android app unchanged: Android's own Bluetooth stack does the routing.

## Why
Users want to talk on calls from the Mac, with the voice moved from the phone like with AirPods.

## Design notes
- The helper speaks JSON lines over stdin/stdout. Commands: `devices`, `connect`, `disconnect`, `route`, `prefer`, `quit`. Events: `state`, `devices`, `error`. Events never carry phone numbers or caller names; caller details still come over the encrypted bridge link.
- Rust (`src/voice.rs`) validates every input (Bluetooth address format, route), clips helper text, restarts the helper if it exits (5 s), and the helper exits when the app closes its stdin.
- Classic Bluetooth is separate from the BLE message link. Call audio needs the phone within Bluetooth range even when texts go over Wi-Fi or USB.
- "Calls on phone": Android still sends audio to a connected hands-free device first; the helper hands it straight back to the phone. A short blip at call start is expected.

## Setup for the user
1. Mac: System Settings, Bluetooth. Pair the phone (accept the code on both). On the phone, in the Mac's Bluetooth details, keep **Phone calls** on.
2. SMS Bridge on the Mac: "Calls on this Mac", Find phone, pick it, Use for calls. Badge turns "Ready".
3. First call on the Mac: allow the microphone.

## How to test
- `mac-app/voice-helper/test.sh` (28 pure-code tests), `cd mac-app/src-tauri && cargo test`.
- Real device: incoming call, Answer on the Mac banner, hear the caller on the Mac, caller hears you, no echo. "Move to phone" and "Move to Mac" during the call. Hang up from the Mac. Outgoing call from the Mac. "Calls on phone" keeps the voice on the phone. Turn Bluetooth off on the phone: badge goes to "Connecting…", recovers when back.

## Not verified (updated 2026-12-07: tried on a real phone, voice channel fails, see ADR 0003 Result)
- Not tried with a real phone call: no Android phone was connected during development (only emulators, which have no Bluetooth). `IOBluetoothHandsFreeDevice` is an old Apple API; it is in the macOS 27 SDK and not deprecated, but its behaviour on current macOS is not proven.
- Whether macOS exposes the SCO voice as a Core Audio device the helper can find (matched by Bluetooth address in the device UID, then by name). If not, the UI shows "macOS did not create an audio device for it".
- Signed Developer ID builds: the helper must also be signed with hardened runtime and the audio-input entitlement; `scripts/release-mac.sh` has not been run with a real identity.

## Rollback
Revert the commit. Users can also press "Turn off" under "Calls on this Mac"; the app then behaves exactly as before. Delete `voice.json` to clear the choice.
