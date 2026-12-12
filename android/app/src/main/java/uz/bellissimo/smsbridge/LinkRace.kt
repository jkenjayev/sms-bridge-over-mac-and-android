package uz.bellissimo.smsbridge

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Opens several links at once and keeps the best one that opened. No Android types, so it can be
 * unit-tested.
 *
 * As soon as one link opens, the race waits only as long as a more preferred link could still
 * reasonably take ([graceFor]); then the most preferred open link wins and every other one is
 * closed. The most preferred link opening ends the race at once.
 */
object LinkRace {

    data class Won<T>(val attempt: ConnectionPlan.Attempt, val link: T)

    /**
     * [open] returns the open link, or null if it could not open. It must clean up after itself
     * when cancelled. [close] is called for every link that opened but lost.
     */
    suspend fun <T : Any> run(
        attempts: List<ConnectionPlan.Attempt>,
        graceFor: (ConnectionPlan.Attempt) -> Long,
        open: suspend (ConnectionPlan.Attempt) -> T?,
        close: (T) -> Unit,
        nowMs: () -> Long = System::currentTimeMillis,
    ): Won<T>? {
        if (attempts.isEmpty()) return null
        val results = Channel<Pair<ConnectionPlan.Attempt, T?>>(Channel.UNLIMITED)
        return coroutineScope {
            val jobs = attempts.map { attempt ->
                launch {
                    delay(attempt.startDelayMs)
                    val link = try {
                        withTimeoutOrNull(attempt.timeoutMs) { open(attempt) }
                    } catch (e: CancellationException) {
                        throw e
                    } catch (_: Exception) {
                        null
                    }
                    // trySend never suspends here, so a link that opened is never lost to cancellation.
                    if (results.trySend(attempt to link).isFailure) link?.let(close)
                }
            }
            val pending = attempts.toMutableSet()
            var best: Won<T>? = null
            var decided = false
            try {
                var deadline: Long? = null
                while (pending.isNotEmpty()) {
                    val next = if (deadline == null) {
                        results.receive()
                    } else {
                        withTimeoutOrNull((deadline - nowMs()).coerceAtLeast(0)) { results.receive() } ?: break
                    }
                    val (attempt, link) = next
                    pending.remove(attempt)
                    if (link != null) {
                        val current = best
                        if (current == null || attempt.priority < current.attempt.priority) {
                            current?.let { close(it.link) }
                            best = Won(attempt, link)
                        } else {
                            close(link)
                        }
                    }
                    val leader = best ?: continue
                    val better = pending.filter { it.priority < leader.attempt.priority }
                    if (better.isEmpty()) break
                    // Restart the wait only when the leader changes; a failed contender doesn't extend it.
                    if (link != null && leader.link === link) deadline = nowMs() + better.maxOf(graceFor)
                }
                decided = true
            } finally {
                jobs.forEach { it.cancel() }
                // Cancelled from outside: nobody will use the leader, so it is closed too.
                if (!decided) best?.let { close(it.link) }
                results.close()
                // Links that opened after the decision.
                while (true) {
                    val late = results.tryReceive().getOrNull() ?: break
                    late.second?.let { if (!decided || it !== best?.link) close(it) }
                }
            }
            jobs.forEach { it.join() }
            while (true) {
                val late = results.tryReceive().getOrNull() ?: break
                late.second?.let { if (it !== best?.link) close(it) }
            }
            best
        }
    }
}
