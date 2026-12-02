# 2026-12-02: Mac install without "damaged" or "unidentified developer"

## What
The Mac bundle is configured for hardened runtime with `entitlements.plist` (Bluetooth) and `Info.plist` (Bluetooth and local-network descriptions, Bonjour service). `scripts/release-mac.sh` builds, signs with a Developer ID, notarizes, staples and verifies the app and DMG.

## Why
macOS shows "app is damaged" or warns about malware for downloaded apps that are not signed with a Developer ID and notarized by Apple. There is no setting in the app that can avoid this; only signing and notarization do.

## What you must provide (not in the repo)
- A paid Apple Developer account and a "Developer ID Application" certificate in the build Mac's Keychain.
- Notarization credentials as environment variables (see the script header). Keep them in the Keychain or CI secrets. Never paste them into chat or commit them.

## How to test
Run `scripts/release-mac.sh` on a Mac with the certificate. It ends with `codesign`, `spctl` and `stapler` checks. Then download the DMG on another Mac and open it: no warning should appear.

## Status
**Not done here**: this Mac has no Developer ID identity, so signing and notarization were not run. Until then, a downloaded build will still show the warning. For your own quick test only, `xattr -dr com.apple.quarantine "/Applications/SMS Bridge.app"` removes the quarantine flag; do not ask other people to do this.

## Rollback
Remove the two `macOS` keys in `tauri.conf.json`, `Info.plist`, `entitlements.plist` and the script.
