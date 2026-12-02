# 2026-12-02: Call control from the Mac (answer, decline, hang up, dial)

## What
- Phone to Mac: `call_state` (ringing, active, ended, missed, with caller number and contact name). Mac to phone: `call_action` (answer, decline, hangup, dial). Both are sealed like every other message, over whichever link is in use (Wi-Fi, USB, Bluetooth, relay fallback).
- Android: `CallTracker` turns the system phone-state broadcasts into one update per change; `CallControl` answers (`acceptRingingCall`), ends or rejects (`endCall`) and dials (`placeCall`). Call updates are sent live and never queued, because a late "ringing" is wrong.
- Mac: call banner with **Answer** / **Decline** / **Hang up**, a notification for incoming and missed calls, and a **Call** button in a conversation header that dials that number from the phone.
- New phone permissions: `READ_PHONE_STATE`, `READ_CALL_LOG` (caller number), `ANSWER_PHONE_CALLS`, `CALL_PHONE`.

## Limit: the voice stays on the phone
Android does not let apps take call audio or use the microphone during a call, and macOS cannot act as a phone headset. So the Mac controls the call, but you talk through the phone, its speaker, or headphones paired to the phone. The banner says so.

## Why
Answer, decline and dial calls without picking up the phone, using only the existing links (no softphone, no SIP).

## How to test
- Automated: `cargo test` (bridge-core protocol, Mac `calls.rs` rules), `./gradlew testDebugUnitTest` (`CallTrackerTest`).
- Real devices: grant all permissions on the phone. Call the phone: Mac shows the banner and a notification with the name. **Answer** picks up on the phone. **Hang up** ends it. Call again and **Decline**. Miss a call: "Missed call" shows. Open a conversation with a phone number and click **Call**: the phone dials. Repeat on Wi-Fi, USB and Bluetooth.
- Not verified on a real phone yet: `placeCall` from a background service, and the caller number on Android 10 to 15 (some phones send it in a second broadcast; handled, but untested).

## Risks
- `READ_CALL_LOG` is a sensitive permission. Numbers and names go only to the paired Mac, encrypted, and are never logged.
- The Mac can end a call on the phone. Commands are checked on both sides against the real call state.

## Rollback
Revert the commit. Old Mac and phone builds ignore unknown message types, so mixed versions do not break SMS.
