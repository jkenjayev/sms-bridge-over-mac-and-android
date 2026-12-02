# Intel Mac build

## What
Mac app can now be built for Intel (x86_64) as well as Apple silicon. `scripts/release-mac.sh` takes an optional `MAC_TARGET` (`aarch64-apple-darwin`, `x86_64-apple-darwin`, `universal-apple-darwin`). No app code changed.

## Why
Colleagues with Intel MacBooks could not run the Apple-silicon-only build.

## How to build
```bash
rustup target add x86_64-apple-darwin
cd mac-app/src-tauri
cargo tauri build --target x86_64-apple-darwin --bundles app
```
Output: `target/x86_64-apple-darwin/release/bundle/macos/SMS Bridge.app`. For a single app that runs on both: `--target universal-apple-darwin` (needs `aarch64-apple-darwin` installed too).

Without a Developer ID the app is ad-hoc signed (`codesign --force --deep --sign -`) and other Macs show the Gatekeeper warning, same as before.

## How to test
- `lipo -archs "<app>/Contents/MacOS/sms-bridge-mac"` prints `x86_64`.
- On an Intel Mac: unzip `SMS-Bridge-mac-intel.zip`, move to Applications, right-click Open (or `xattr -dr com.apple.quarantine`), pair and check SMS, links, call banner.
- Not run on a real Intel Mac yet: this machine is Apple silicon, build was only checked by architecture.

## Rollback
Revert this commit. Delete `dist/SMS-Bridge-mac-intel.zip`.
