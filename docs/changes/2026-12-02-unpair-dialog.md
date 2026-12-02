# 2026-12-02: Unpair works on the Mac, with a friendlier button

## What
- The Mac **Unpair** button asked for confirmation with `window.confirm` and reported errors with `window.alert`. The desktop webview shows neither, so the click did nothing and failures were invisible. Replaced both with an in-app dialog ("Say goodbye to <phone>?", **Keep connected** / **Unpair**). A failure (for example a Keychain error) now shows inside the dialog and the button can be retried.
- The button is now a soft rose pill with a broken-link icon that wiggles on hover (respects reduced motion), in light and dark mode.

## Why
Unpair did nothing, so a phone could not be disconnected from the Mac.

## How to test
1. Pair a phone, click **Unpair**: the dialog opens. **Keep connected** closes it and nothing changes.
2. Click **Unpair** in the dialog: the app returns to the pairing screen and the conversations are gone. Keychain Access no longer has the `uz.bellissimo.smsbridge` entry.
3. Pair again with a new code.

## Limits
No automated test covers this UI code; it was exercised in a browser preview with a stubbed backend (cancel, backend failure, success). The unpair command itself writes to the real Keychain, so it has no unit test.

## Rollback
Revert the commit; `index.html`, `styles.css` and `app.js` return to the previous confirm flow.
