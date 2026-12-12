# ADR 0005: Race the links and acknowledge important messages

Date: 2026-12-12. Status: accepted. Supersedes the "tried in order" part of ADR 0002.

## Context
Reconnecting was slow and messages could be lost. The phone tried each link in turn, waiting up to 12 s (Bluetooth 20 s) for each, and slept up to 60 s between rounds. A frame handed to a WebSocket or Bluetooth queue was considered delivered even if the link died a moment later.

## Decision
- **Race all usable links at once** and keep the most preferred one that opens. Wait only a short, per-link grace for a better link after the first one opens. Considered and rejected:
  - Keeping the order with shorter timeouts: a stale address still delays every fallback.
  - Keeping several links open all the time: more battery and more state on both sides for little gain.
- **Make before break.** While on a lesser link, look for a better one and switch only after it has opened.
- **Application-level acks for messages that matter** (`sms_received`, `send_result`, `send_sms`). The sender keeps them and resends on reconnect and on a timer; the receiver acks before its duplicate check. Other messages stay fire-and-forget. Rejected: TCP-level guarantees, which do not survive a socket dying with bytes still queued.
- **Mac gives up on `send_sms` after 2 minutes** and shows it as failed. A late SMS is worse than a visible failure. The phone keeps incoming SMS for up to 23 hours, because losing one is worse than delivering it late.
- One backoff formula (1 s doubling to 15 s, plus up to 25% jitter) shared by both apps.

## Consequences
- One new message type (`ack`). Both apps should be updated together (see the change note).
- Duplicates are possible by design and are dropped by message id on both sides.
