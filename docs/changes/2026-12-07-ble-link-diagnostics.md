# 2026-12-07: Say why the Bluetooth link does not connect

## What
- Mac `ble.rs`: a scan round now records what it saw and why a phone was not used, and the Mac shows a specific hint instead of "Looking for your phone…" forever:
  - no phone advertising: "No phone found over Bluetooth yet. On the phone pick Bluetooth and keep SMS Bridge open. If this stays, check System Settings > Privacy & Security > Bluetooth."
  - phone found, tag does not match: paired with a different Mac, unpair on both sides.
  - phone found, no tag characteristic: different app version on the phone.
  - phone found, connection or read failed: turn the phone's Bluetooth off and on.
- The hint of the last round stays on screen between retries; before it flipped back to "Looking…" for most of every 20 s round.
- A failed connection (often temporary) is now retried inside the same 20 s round; before the phone was blacklisted for the rest of the round after one failure. A wrong tag or version is still not retried.
- One log line per failed round: `no Bluetooth phone this round saw_phone=… failure=…` (no device ids, names or tags).

## Why
With the Bluetooth link selected, the phone showed "Waiting for <Mac> over Bluetooth…" and the Mac showed "Looking for your phone…" with no way to tell a missing permission, a pairing mismatch and a connection error apart. The phone side was checked on a real Galaxy A23: it advertises the service in 20 s windows, so the problem is on the Mac side or in the pairing.

## How to test
- `cd mac-app/src-tauri && cargo test` (hint and failure-ranking tests).
- Real: select Bluetooth on both. Hint should change within about 25 s to one of the messages above. Use the log line to confirm: `RUST_LOG=info "/Applications/SMS Bridge.app/Contents/MacOS/sms-bridge-mac"`.
- Mismatch: pair the phone with a different Mac or Unpair only on the Mac, select Bluetooth on both: expect "paired with a different Mac".

## Limits and risks
- This does not fix the cause by itself: it shows which one it is. The likely causes are the macOS Bluetooth permission (not granted or reset for the new install) and the Mac holding no pairing for this phone.
- Not tested with the real failure on the Mac; only the decision logic is unit tested.

## Rollback
Revert the commit.
