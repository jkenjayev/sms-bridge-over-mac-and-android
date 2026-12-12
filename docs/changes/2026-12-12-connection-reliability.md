# 2026-12-12: Faster, more reliable connection between the phone and the Mac

## What
**Phone (Android)**
- **Links race instead of queuing.** Every usable link (the selected one, Wi-Fi at the address mDNS found, Wi-Fi at the last address that worked, USB, the relay) is opened at the same time. The best one that opens wins; the others are closed (`LinkRace.kt`, `ConnectionPlan.kt`).
  - Once a link opens, the phone still waits a moment for a better one: up to 2.5 s for the selected link, 10 s for Bluetooth, 0.3 s for anything else.
  - The relay starts 1.5 s after the direct links, so a working Wi-Fi or USB link wins without a relay round trip.
  - Before this change the links were tried one after another, and each failure cost up to 12 s (Bluetooth 20 s). A stale Wi-Fi address held up USB and the relay.
- **Shorter timeouts.** Wi-Fi and USB get 5 s to connect (they answer in milliseconds when they work). The relay gets 12 s.
- **Remembers the Mac's Wi-Fi address.** Android's mDNS can take many seconds to answer, so the last address that worked is tried at once. It is stored together with the pairing's LAN tag, so an address from an earlier pairing is never used (`LinkPrefs.lastLan`).
- **Reacts to network changes.** A Wi-Fi network callback wakes the loop at once, restarts mDNS discovery, and drops a Wi-Fi link as soon as Wi-Fi goes away instead of waiting for a timeout. A newly found Mac address also wakes the loop.
- **Retry waits are shorter.** They double from 1 s up to 15 s (was 60 s), with random jitter. Any network change ends the wait early. mDNS discovery is restarted every third failed round, and after a failed start (it used to stay dead).
- **Moves to a better link without a gap.** While on a lesser link (for example the relay, or Wi-Fi when USB is selected), the phone looks for a better one every 30 s and on every network change. When one opens, it switches first and closes the old link after.
- **Notices dead links faster.** The WebSocket ping went from 25 s to 15 s, so a dead link is noticed within about 30 s. A session that drops within 10 s counts as a failure and backs off, so a flapping link does not spin.
- **SMS are not lost any more.** Incoming SMS and send results stay in the new `Outbox` until the Mac acknowledges them.
  - They are sent again on every new link, and every 8 s while unanswered. They are kept for up to 23 hours; the Mac rejects anything older than 24 hours.
  - Pings are sent once and dropped after 30 s.
  - Before this change, a message handed to a socket that died a moment later was gone.
- The phone acknowledges `send_sms` from the Mac. It sends the ack before its duplicate check, so a resend caused by a lost ack is still acknowledged.

**Mac**
- Acknowledges `sms_received` and `send_result` (`router.rs`). The ack is sent before the duplicate check, as on the phone.
- **Keeps `send_sms` until the phone acknowledges it** (`delivery.rs`, `AppState::send`).
  - It is sent again on every new phone connection, when the phone reappears on the relay, and every 8 s while unanswered.
  - After 2 minutes without an ack, the message is marked **failed** so the user can decide whether to retry. This avoids an SMS going out long after it was written.
- Wi-Fi/USB server: pings every 10 s (was 25 s) and drops a silent link after 35 s (was 90 s). A phone that vanished no longer looks connected for a minute and a half.
- Relay client: retry waits double from 1 s up to 15 s (was 60 s), with jitter.

**Shared**
- New message `ack { ack_id }` and `Payload::needs_ack()` (`crates/bridge-core/src/protocol.rs`, mirrored as `Outbox.needsAck`).
- `reconnect_delay_ms` in `crates/bridge-core/src/link.rs`, mirrored as `ConnectionPlan.retryDelayMs`. Both are tested against the same values.

## Follow-up after the first device test (same day)
The first real-device run (Galaxy A23, USB and Bluetooth) worked, but showed three problems, now fixed:
1. **An unpaired Mac hung up without a word.** With no pairing and no code shown, the Mac closed every connection before answering. The phone could not tell why and said "Looking for…" for 3 minutes. Now the Mac answers **404 not found** (`lan::path_allowed`), which the phone already reads as "this Mac doesn't recognise the phone". The phone says so on the first try.
2. **Pairing waited 10 s for Bluetooth.** With Bluetooth selected, the phone had USB open but kept waiting for Bluetooth before using it. Now Bluetooth gets no extra wait: the first open link is used at once. The first look for a better link comes 1 s after connecting (`FIRST_UPGRADE_CHECK_MS`), so Bluetooth still takes over within seconds, without a gap.
3. **"Paired with a different Mac" over Bluetooth, twice.** Right after the re-pair, the Mac read an old tag over Bluetooth. Android keeps one GATT database per phone, so a Bluetooth session from before the re-pair could briefly sit next to the new one. Two changes:
   - The phone now allows one Bluetooth session at a time: opening a new one closes the old one. Closing removes the service from the GATT database at once (`clearServices`).
   - If the Mac still sees two tags, it retries shortly instead of turning the phone away for the whole scan round (`ble::tag_count_ok`).

## Why
The user reported: "The connection is not good, the long waits, fails."

The code showed these causes:
- The phone tried links one after another, up to 12 s each, and waited up to 60 s between rounds.
- The phone ignored network changes, and a failed mDNS discovery was never restarted.
- The Mac only noticed a vanished phone after 90 s.
- Neither side resent a message that a dying socket had swallowed.

## How to test
- Automated:
  - `cargo test` at the repo root (bridge-core: ack wire format, `needs_ack`, backoff).
  - `cargo test` in `mac-app/src-tauri`: `delivery.rs` outbox, and in `state.rs` resend on reconnect, no resend after ack, pings not kept, offline send not queued, give-up.
  - `./gradlew :app:testDebugUnitTest` in `android`: `LinkRaceTest`, `OutboxTest`, `ConnectionPlanTest`.
- On devices: follow `docs/testing/real-device-checklist.md` section 13, "Connection speed and recovery". Main checks:
  - Toggle Wi-Fi on the phone: it should reconnect within a few seconds.
  - Turn off the Mac's Wi-Fi while an SMS arrives, then turn it back on: the SMS appears on the Mac, once.
  - Unplug USB while on USB: the phone moves to Wi-Fi without a long wait.

## Compatibility
Update both apps together.
- A new phone with an old Mac never gets acks: it resends each SMS every 8 s. The old Mac shows each one only once (it drops duplicates by id), but the traffic continues until the Mac is updated.
- An old phone with a new Mac ignores the acks, and `send_sms` is marked failed after 2 minutes even if it went out.

## Risks and security
- **Duplicate SMS (low).** If the phone sends an SMS, then loses both the ack and its in-memory list of seen ids (for example, Android kills the service) within the 2-minute window, a Mac resend could send the SMS twice. To fix it fully, the phone would need to keep the ids of sent `send_sms` messages on disk.
- **Remembered Wi-Fi address (low).** If the address now belongs to another device, the phone sends it one WebSocket request. That request carries the LAN tag in the URL, exactly as on every Wi-Fi connect today. No keys or message content are exposed: frames are end-to-end encrypted and the tag only proves membership in this pairing.
- **Battery (low).** Pings are a little more frequent (15 s on the phone, 10 s on the Mac). When Bluetooth is selected but not working, the phone advertises for up to 20 s every 30 s while it is on another link.
- Nothing new is logged. Acks carry only a random message id.

## Rollback
Revert the commit. There are no stored formats to migrate; the only new preference, `smsbridge_link/last_lan` on the phone, is ignored by older builds.
