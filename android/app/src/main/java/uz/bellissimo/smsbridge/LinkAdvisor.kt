package uz.bellissimo.smsbridge

/**
 * Decides what the phone tells the user while the Mac can't be reached, and when to suggest
 * re-pairing. Pure logic (no Android types) so it can be unit-tested.
 *
 * Why: the Mac keeps an unconfirmed pairing only in memory and ignores phones when it holds no
 * pairing at all, so after a Mac reinstall or restart the phone would otherwise say
 * "Looking for <Mac>…" forever.
 */
class LinkAdvisor(startedAtMs: Long) {

    companion object {
        const val UNCONFIRMED_AFTER_MS = 2 * 60_000L
        const val NOT_FOUND_AFTER_MS = 3 * 60_000L
    }

    data class Advice(val text: String, val needsRepair: Boolean)

    private var waitingSince = startedAtMs
    private var rejected = false

    /** The Mac answered and the pairing is confirmed: start counting from zero again. */
    @Synchronized fun onLinked(nowMs: Long) {
        waitingSince = nowMs
        rejected = false
    }

    /** The Mac's Wi-Fi server answered the handshake with "not found": it does not know this phone. */
    @Synchronized fun onRejected() {
        rejected = true
    }

    /** [defaultText] is what the status would say if nothing looked wrong yet. */
    @Synchronized fun advice(confirmed: Boolean, macName: String, nowMs: Long, defaultText: String): Advice {
        val waitedMs = (nowMs - waitingSince).coerceAtLeast(0)
        return when {
            rejected -> Advice(
                "$macName doesn't recognise this phone. Tap “Re-pair with Mac” and scan a new code.",
                needsRepair = true,
            )
            !confirmed && waitedMs >= UNCONFIRMED_AFTER_MS -> Advice(
                "Pairing with $macName didn't finish. On the Mac click “Show pairing code”, then scan it again.",
                needsRepair = true,
            )
            confirmed && waitedMs >= NOT_FOUND_AFTER_MS -> Advice(
                "Can't reach $macName for ${waitedMs / 60_000} min. Open SMS Bridge on the Mac. " +
                    "If it was reinstalled or reset, re-pair.",
                needsRepair = true,
            )
            else -> Advice(defaultText, needsRepair = false)
        }
    }
}
