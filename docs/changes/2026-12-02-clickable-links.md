# 2026-12-02: Web links in messages open in the browser

## What
- Mac: `http://`, `https://` and `www.` links in a message are underlined and clickable. A click opens the link in the default browser. `www.x` opens as `https://www.x`. Bare domains without either prefix are not treated as links.
- Detection is `mac-app/ui/links.js` (pure function, node tests in `links.test.js`). Trailing punctuation is left out of the link; a closing bracket stays only when the link has the matching opening one.
- New command `open_link` (`src-tauri/src/links.rs`) re-validates the URL in Rust before opening it with `/usr/bin/open -- <url>` (no shell). Only `http` and `https`, a host is required, at most 2048 characters, no spaces or control characters, no `user@` or `user:pw@` part (a common phishing trick).
- Message text is still inserted with `textContent` and text nodes, never as HTML. The link text is the URL itself, and hovering shows `Open <url>`.

## Why
Messages from services (payment pages, delivery tracking) carry links that could not be opened from the Mac.

## How to test
- `cd mac-app && node --test ui/` (8 tests) and `cd mac-app/src-tauri && cargo test` (links tests).
- Real app: send the phone `Pay at https://example.com/a?b=1.` and `see www.example.com`. Both are underlined; the trailing dot is not part of the first link. Click: the browser opens the right page. A text with `javascript:alert(1)` or `https://bank.example@evil.example` shows plain text or an error under the reply box, and nothing opens.

## Risks
- A link in an SMS can be phishing. The app opens only what the user clicks and shows the exact URL, but does not check reputation. Sender-spoofed texts look the same as real ones on the phone, too.
- Link clicks in the webview itself are not enabled: the UI uses a button-like anchor with `href="#"`, so the app window never navigates away.

## Rollback
Revert the commit. No data or config changes.
