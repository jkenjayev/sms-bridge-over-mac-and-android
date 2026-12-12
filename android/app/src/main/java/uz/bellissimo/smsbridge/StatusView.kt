package uz.bellissimo.smsbridge

import java.text.DateFormat
import java.util.Date

/** Where the connection to the Mac stands, for the screen and its loaders. */
enum class LinkPhase { NOT_PAIRED, CONNECTING, PAIRING, CONNECTED, PROBLEM }

/**
 * The connection as the service reports it. [sinceMs]: when the current phase began.
 * [retryAtMs]: when the next connect attempt starts, or 0 while one is running.
 */
data class LinkState(
    val phase: LinkPhase = LinkPhase.NOT_PAIRED,
    val sinceMs: Long = 0,
    val retryAtMs: Long = 0,
)

/**
 * What the status card shows: a spinner while work is under way, a second quieter line, and
 * whether "Try now" is offered. Pure logic (no Android views) so it can be unit-tested.
 */
object StatusView {
    enum class Tone { OK, BUSY, WARN, IDLE }

    data class View(val tone: Tone, val spinner: Boolean, val detail: String, val canRetryNow: Boolean)

    fun of(state: LinkState, nowMs: Long, clock: (Long) -> String = ::clockTime): View = when (state.phase) {
        LinkPhase.NOT_PAIRED -> View(Tone.IDLE, spinner = false, detail = "", canRetryNow = false)
        LinkPhase.CONNECTED -> View(
            Tone.OK, spinner = false,
            detail = if (state.sinceMs > 0) "Since ${clock(state.sinceMs)}" else "",
            canRetryNow = false,
        )
        LinkPhase.PAIRING -> View(
            Tone.BUSY, spinner = true,
            detail = "Keep the pairing code open on the Mac until this says Connected.",
            canRetryNow = false,
        )
        LinkPhase.CONNECTING -> {
            val waitMs = state.retryAtMs - nowMs
            if (state.retryAtMs > 0 && waitMs > 500) {
                View(Tone.BUSY, spinner = true, detail = "Next try in ${seconds(waitMs)}", canRetryNow = true)
            } else {
                View(Tone.BUSY, spinner = true, detail = "Trying now…", canRetryNow = false)
            }
        }
        LinkPhase.PROBLEM -> View(Tone.WARN, spinner = false, detail = "", canRetryNow = true)
    }

    /** "5 s", or "1 min 5 s" once it is a minute or more. */
    fun seconds(ms: Long): String {
        val total = ((ms + 999) / 1000).coerceAtLeast(1)
        return if (total < 60) "$total s" else "${total / 60} min ${total % 60} s"
    }

    private fun clockTime(ms: Long): String = DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(ms))
}
