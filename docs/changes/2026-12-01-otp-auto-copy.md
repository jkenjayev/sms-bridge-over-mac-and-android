# 2026-12-01: Auto-copy verification codes

## What
When an SMS with a code arrives, the Mac copies the code to the clipboard and shows "Code 123456 copied". The clipboard is cleared after 60 seconds if it still holds that code. Codes received more than 5 minutes ago are not auto-copied.

## Why
The main use is logging in on the Mac with codes sent to the Android phone. Auto-copy removes the click; the age limit and the timed clear keep stale or old codes from lingering on the clipboard.

## How to test
1. `cargo test -p bridge-core otp` (code detection and the 5-minute rule).
2. Manual: send "Your code: 123456" to the phone. Expect the notification "Code 123456 copied"; press Cmd+V in any field and see 123456.
3. Manual: wait 60 seconds, press Cmd+V again. Expect nothing pasted.
4. Manual: receive a code, then copy some other text within 60 seconds. After 60 seconds, the other text must still be on the clipboard.
5. Manual: turn off the phone's internet, receive a code, wait 6 minutes, reconnect. Expect a normal notification without auto-copy.

## Rollback
Revert this change; the earlier click-to-copy chip and the menu bar "Copy latest code" item are unchanged.
