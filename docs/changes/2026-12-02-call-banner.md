# 2026-12-02: FaceTime-style incoming call banner on the Mac

## What
- When the phone rings, a small always-on-top banner appears at the top right of the main screen, over other apps and on every desktop: caller name (or number), avatar, round **Decline** and **Answer** buttons. `mac-app/ui/call.html|css|js`, `src-tauri/src/callwindow.rs`.
- A ring sound (`Funk.aiff`, via `/usr/bin/afplay`) repeats every ~1.2 s while the call rings, for at most 45 s. It stops as soon as the call is answered, declined, missed or ended.
- The banner hides on any other call state, and after Answer or Decline. The in-app call bar from the previous change stays for active calls (**Hang up**).
- If the banner cannot be shown, the app falls back to a normal macOS notification. Missed calls still use a normal notification.
- Capability `default.json` now lists the `call` window.

## Why
A normal macOS notification from this app has no Answer or Decline buttons (the notification plugin supports actions on mobile only), so a banner window is how to get FaceTime's behaviour.

## How to test
`cargo test` (`keeps_ringing` rules). Real: call the phone from another number. Banner appears top right within a second or two with a ring; **Answer** picks up on the phone and the banner goes away; **Decline** rejects; if the caller hangs up first, the banner disappears and the ring stops. Try with another app in full screen.

## Limits and risks
- Not verified on a real Mac yet: the banner may take keyboard focus when it appears, and full-screen Spaces may behave differently by macOS version.
- The window is square and plain, not the system's rounded notification style.
- Sound uses a built-in macOS sound; there is no mute switch yet (system volume or Do Not Disturb silences it).

## Rollback
Revert the commit.
