# ADR 0004: Shared clipboard, automatic from the Mac, one tap from the phone

Date: 2026-12-10. Status: accepted.

## Context
The user wants short copied text to appear on the other device's clipboard, in both directions. Android 10 and later only let the app in front (or the default keyboard) read the clipboard; a background service cannot see new copies.

## Decision
- **Mac → phone is automatic.** The Mac polls its clipboard every 0.5 s and sends new short text. Android lets a background service write the clipboard.
- **Phone → Mac uses a Quick Settings tile and the Share menu.** The tile opens an invisible screen, which is in front and so may read the clipboard. Rejected:
  - Reading in the background: Android blocks it.
  - A custom keyboard (IME): would read every copy, but asks the user to switch keyboards, sees all typing, and is too much risk and work for this.
  - Accessibility service: same over-reach, and Google Play restricts it.
- **Limit 100 characters**, counted in characters, the same in Rust and Kotlin. Blank text is ignored.
- **No queue.** Clipboard text matters only now; when the phone is offline the copy is dropped, and the phone tells the user at once.
- **Passwords are not filtered** (the user chose this). See the change note for how to add the filter later.

## Consequences
- One new message type (`clipboard_text`). Older apps ignore it (unknown type).
- Every clipboard write in the Mac app must go through `ClipSync::write`, or it will be sent to the phone.
