# 2026-12-01: Phone tells you when to re-pair

## What
The Android app now says what is wrong when it can't reach the Mac, instead of showing "Looking for <Mac>…" forever:
- Paired and confirmed, Mac not reachable for 3 minutes: "Can't reach <Mac> for N min. Open SMS Bridge on the Mac. If it was reinstalled or reset, re-pair."
- Pairing started but never confirmed for 2 minutes: "Pairing with <Mac> didn't finish. On the Mac click “Show pairing code”, then scan it again."
- The Mac's Wi-Fi server answers 404 (it does not know this phone): "<Mac> doesn't recognise this phone. Tap “Re-pair with Mac” and scan a new code."
In all three cases the main button changes from "Pair with a different Mac" to "Re-pair with Mac".

## Why
The Mac keeps a pending pairing only in memory and ignores phones when it holds no pairing (for example after the Mac app was replaced and restarted). The phone kept its record and waited silently, so texts never reached the Mac and nothing explained why.

## How
New `LinkAdvisor` (pure Kotlin, no Android types) decides the text and the re-pair flag. `BridgeService` calls it while waiting, marks the link healthy on `pair_ok` or a confirmed connection, and reports a 404 on the Wi-Fi handshake as a rejection. `MainActivity` observes `BridgeService.needsRepair`.

## How to test
1. `cd android && ./gradlew :app:testDebugUnitTest` (see `LinkAdvisorTest`).
2. Manual: pair phone and Mac, then quit SMS Bridge on the Mac. After 3 minutes the phone shows the "Can't reach" text and "Re-pair with Mac".
3. Manual: start pairing on the phone, then restart the Mac app. After 2 minutes expect the "didn't finish" text.
4. Manual: re-pair. Expect "Connected to <Mac>" and the button back to "Pair with a different Mac".

## Limits
- The Mac sends no explicit "unknown phone" signal when it holds no pairing; it just stays silent. So that case is detected by timeout (2 or 3 minutes), not instantly.
- The service and activity wiring has no automated test (needs an instrumented test); the decision logic does.

## Rollback
Revert `LinkAdvisor.kt`, `LinkAdvisorTest.kt`, and the edits in `BridgeService.kt` and `MainActivity.kt`. No data or protocol changes.
