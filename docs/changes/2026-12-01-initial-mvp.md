# 2026-12-01: Initial MVP

## What
First version of the relay, the Mac app and the Android app (see CHANGELOG 0.1.0).

## Why
Bring Android SMS to the Mac with receive, reply, contact names and OTP copy, Wi-Fi first with a relay fallback.

## How to test
1. `cargo test` at the repo root (bridge-core and relay).
2. `cd mac-app/src-tauri && cargo test --lib` (input validation).
3. `cd android && ./gradlew :app:testDebugUnitTest` (Kotlin crypto must match the Rust vectors).
4. Manual, same Wi-Fi: pair, send an SMS to the phone from another phone, check the Mac notification, reply from the Mac, check the reply arrives and shows "Sent".
5. Manual, relay: run the relay behind TLS, pair with the relay address, turn off phone Wi-Fi, repeat step 4.
6. Manual, OTP: send "Your code: 123456", click the code chip, paste.
7. Negative: scan a code after 10 minutes (pairing must fail), unpair on the Mac (phone must stop delivering).

## Rollback
New project, no migrations. Uninstall the apps; on the Mac remove the Keychain item `uz.bellissimo.smsbridge`; stop the relay container.
