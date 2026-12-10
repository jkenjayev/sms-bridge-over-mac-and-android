# 2026-12-07: Voice diagnostics (why "Move to Mac" does nothing)

## What
- Helper reports failures it used to swallow: a failed hands-free connection ("The phone did not accept the Bluetooth hands-free connection (code N)…", with the Phone calls hint) and a failed voice channel ("The phone's voice channel to this Mac failed to open (code N)…"). The code is the macOS IOReturn value.
- Mac app logs every helper state change at info level: `voice state link=… sco=… call=… audio=… prefer=…`. These events never carry phone numbers or names.

## Why
"Move to Mac" showed no error and no sound, and there was no log to tell whether the phone refused the connection, never opened the voice channel, or macOS had no audio device. Now the sidebar hint and the log say which.

## How to test
- `mac-app/voice-helper/test.sh`, `cd mac-app/src-tauri && cargo test`.
- Real: `RUST_LOG=info "/Applications/SMS Bridge.app/Contents/MacOS/sms-bridge-mac"`, call, answer, press Move to Mac. Expect `voice state` lines (`sco=true audio=true` when it works), or one of the messages above.

## Limits and risks
- Only diagnostics; behaviour is unchanged. Not a fix for the voice not moving.

## Rollback
Revert the commit.
