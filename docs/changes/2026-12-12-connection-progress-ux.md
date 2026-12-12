# Show connection and pairing progress on the phone and the Mac

## What
Both apps now show what the connection is doing instead of a still line of text.

**Phone (status card)**
- A spinner while connecting or pairing; a coloured dot once settled (green connected, amber problem, grey not paired).
- A second line: "Trying now…", "Next try in 5 s", "Since 14:02", or, while pairing, "Keep the pairing code open on the Mac until this says Connected."
- **Try now** skips the wait before the next attempt (shown while waiting and when there is a problem).
- After a link drops, the status says "Reconnecting to <Mac>…" at once; before, it kept saying "Connected" during the back-off.
- The service reports a `LinkState` (phase, since, next retry) next to the status text; `StatusView` turns it into what the card shows.

**Mac window**
- Sidebar: a spinning ring instead of the dot while connecting, "Connecting to <phone>…" with "Looking over Wi-Fi"; after 20 s "Still looking for <phone>…" with what to check; after a minute an amber warning, "Can't reach <phone> for N min". When connected: "Connected over USB" and "Since 14:02".
- Pairing: under the QR code, "Waiting for the phone to scan the code…" with a spinner and a live countdown ("Code expires in 9:41"), then "Phone found. Finishing pairing…" as soon as the phone reaches the Mac. An expired code is greyed out with **Show a new code**.
- "Show pairing code" and "Send" show a small spinner while they work. Send waits while the phone is offline; the message box says "Waiting for the phone to reconnect…".
- `Status` gains `phase` (`unpaired`, `waiting_for_scan`, `pairing`, `connecting`, `connected`), `since_ms` and `pairing_expires_ms`. The wording lives in `ui/status.js` (pure, node tests).

**Mac menu bar**
- The icon carries a status dot (green connected, amber connecting or pairing, grey not paired) and the menu's first line says the state, for example "Connected to Galaxy A23 over Bluetooth". The icon is only redrawn when that changes.

## Also fixed: Mac held a dead Bluetooth link
Found while testing this on the Galaxy A23. After the phone app was reinstalled (or killed) while connected over Bluetooth, Android kept the radio link up, so macOS still reported the phone as connected. The Mac never wrote unless it had something to send and had no idle limit on Bluetooth, so it kept the dead session for minutes and the phone could not get back in (still "Waiting… over Bluetooth" after 2.5 min).
- The Mac now pings over Bluetooth every 10 s. A write to a phone whose Bluetooth service is gone fails at once and ends the session.
- No frame from the phone for 35 s also ends it, the same limit as Wi-Fi and USB.
- Phone: after pairing, the status names the link ("Connected to <Mac> over Bluetooth").

## Why
Connecting and pairing gave no sign of progress: the user could not tell whether the app was working, stuck, or waiting for them.

## How to test
- `cd mac-app/ui && node --test` (status wording, 6 new tests), `cd mac-app/src-tauri && cargo test` (phase, since, expiry, menu bar line and badge), `cd android && ./gradlew :app:testDebugUnitTest` (`StatusViewTest`).
- On devices: see section 14 of `docs/testing/real-device-checklist.md`.

## Rollback
Revert the commit. No stored data or wire format changed; both apps can be rolled back separately.
