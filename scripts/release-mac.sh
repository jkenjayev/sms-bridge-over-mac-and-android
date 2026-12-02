#!/usr/bin/env bash
# Builds, signs and notarizes the Mac app so it opens without a "damaged" or
# "unidentified developer" warning. Needs a paid Apple Developer account.
#
# Set these in your shell or CI secret store. Never put the values in the repo or in a chat:
#   APPLE_SIGNING_IDENTITY   e.g. "Developer ID Application: Company Name (TEAMID)"
#   APPLE_API_KEY            App Store Connect API key id
#   APPLE_API_ISSUER         App Store Connect issuer id
#   APPLE_API_KEY_PATH       path to the AuthKey_<id>.p8 file
# (or, instead of the three API_* values: APPLE_ID, APPLE_PASSWORD (app-specific), APPLE_TEAM_ID)
#
# Optional: MAC_TARGET picks the CPU. Default is this Mac's own.
#   aarch64-apple-darwin      Apple silicon only
#   x86_64-apple-darwin       Intel only
#   universal-apple-darwin    one app for both (needs both rustup targets installed)
set -euo pipefail

cd "$(dirname "$0")/../mac-app/src-tauri"

if [[ -z "${APPLE_SIGNING_IDENTITY:-}" ]]; then
  echo "APPLE_SIGNING_IDENTITY is not set. Without a Developer ID the app will show a warning on other Macs." >&2
  exit 1
fi
if [[ -z "${APPLE_API_KEY:-}" && -z "${APPLE_ID:-}" ]]; then
  echo "Set the notarization credentials (APPLE_API_KEY/APPLE_API_ISSUER/APPLE_API_KEY_PATH, or APPLE_ID/APPLE_PASSWORD/APPLE_TEAM_ID)." >&2
  exit 1
fi

# Tauri signs with the hardened runtime and entitlements from tauri.conf.json, then notarizes and staples.
TARGET_ARGS=()
OUT="target/release"
if [[ -n "${MAC_TARGET:-}" ]]; then
  TARGET_ARGS=(--target "$MAC_TARGET")
  OUT="target/$MAC_TARGET/release"
fi
cargo tauri build "${TARGET_ARGS[@]}" --bundles app,dmg

APP="$OUT/bundle/macos/SMS Bridge.app"
DMG=$(ls "$OUT"/bundle/dmg/*.dmg | head -n 1)

echo "Verifying signature..."
codesign --verify --deep --strict --verbose=2 "$APP"
echo "Gatekeeper assessment..."
spctl --assess --type execute --verbose=2 "$APP"
echo "Notarization ticket..."
xcrun stapler validate "$APP"
xcrun stapler validate "$DMG"
echo "OK: $DMG"
