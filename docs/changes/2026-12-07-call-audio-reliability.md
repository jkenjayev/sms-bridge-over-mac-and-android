# 2026-12-07: Call audio reliability (answer on the Mac, talk on the Mac)

## What
- **Voice is pulled to the Mac automatically.** When a call becomes active and "Calls on Mac" is selected, but the phone has not opened the Bluetooth voice channel, the voice helper waits 2 s and then asks the phone to send the voice to the Mac, up to 3 times. If the phone drops the voice mid-call it asks again. If it still fails it shows: "The phone kept the call voice on the phone. Press Move to Mac, or check that Phone calls is on …". (`HandsFree.swift`, decision logic `voicePull` in `HelperProtocol.swift`.)
- **A manual "Move to Phone / Move to Mac" now wins for the rest of the call.** Before, with "Calls on phone" saved, pressing "Move to Mac" was undone by the helper straight away. The choice is forgotten when the call ends (`effectiveRoute`).
- **Microphone permission is asked when you press "Use for calls"** (and at app start for a saved phone, only the first time), not in the middle of the first call where the caller heard silence until the prompt was answered.
- **Answer warning.** If "Calls on Mac" is selected but Bluetooth hands-free is not connected, the banner and the call bar say "Mac audio not ready: voice on phone" in amber and the Answer button is labelled "Answer on phone". Not set up, or "Calls on phone", stays neutral. (`ui/voicenote.js`, shared by `app.js` and `call.js`.)

## Why
The goal is to answer on the Mac and talk through the Mac speakers and microphone, when the phone cannot be held. The review found three ways a call could end up on the phone silently, or with no sound for the caller.

## How to test
- `mac-app/voice-helper/test.sh` (route and pull rules), `cd mac-app/ui && node --test` (answer wording), `cd mac-app/src-tauri && cargo test`.
- Real phone (not done yet): section 11 of `docs/testing/real-device-checklist.md`, plus:
  - Answer on the Mac with the phone's voice staying on the phone: within about 2 to 6 s the voice moves to the Mac without touching anything.
  - First run: macOS asks for the microphone right after "Use for calls".
  - Turn Bluetooth off on the phone (Calls on Mac still selected), make a call: banner shows the amber warning and "Answer on phone".
  - "Calls on phone", call, "Move to Mac": stays on the Mac until hang-up.

## Limits and risks
- Not verified with a real phone. The automatic pull calls the same Apple API as the manual button; if macOS never creates the voice audio device, nothing here helps and the message "macOS did not create an audio device" still appears.
- The timer runs on the helper's main run loop; timings (2 s, 3 tries) are guesses to be tuned on a real device.
- Still open from the review: a "Test audio" button, the multi-channel microphone format with voice processing, and signed-build entitlements.

## Rollback
Revert the commit. No data or settings format changed.
