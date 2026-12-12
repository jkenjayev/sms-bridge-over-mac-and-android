package uz.bellissimo.smsbridge

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Collections

class LinkRaceTest {
    private fun attempt(label: String, priority: Int, startDelayMs: Long = 0, timeoutMs: Long = 5_000) =
        ConnectionPlan.Attempt(label, "ws://$label", priority, startDelayMs, timeoutMs)

    /** How long each fake link takes to open; null means it fails after that long. */
    private class Fake(val opensAfterMs: Long, val ok: Boolean = true)

    private val closed = Collections.synchronizedList(mutableListOf<String>())

    private fun race(fakes: Map<ConnectionPlan.Attempt, Fake>, grace: Long = 200) = runBlocking {
        LinkRace.run(
            fakes.keys.sortedBy { it.priority },
            graceFor = { grace },
            open = { a -> val f = fakes.getValue(a); delay(f.opensAfterMs); if (f.ok) a.label else null },
            close = { closed.add(it) },
        )
    }

    @Test fun preferredLinkThatOpensFirstWinsAtOnce() {
        val won = race(mapOf(attempt("wifi", 0) to Fake(10), attempt("usb", 1) to Fake(2_000)))
        assertEquals("wifi", won?.link)
        assertTrue("the slow loser never opened", closed.isEmpty())
    }

    @Test fun preferredLinkOpeningWithinTheGraceStillWins() {
        val won = race(mapOf(attempt("wifi", 0) to Fake(100), attempt("usb", 1) to Fake(10)), grace = 1_000)
        assertEquals("wifi", won?.link)
        assertEquals(listOf("usb"), closed)
    }

    @Test fun lesserLinkWinsWhenThePreferredOneIsTooSlow() {
        val start = System.currentTimeMillis()
        val won = race(mapOf(attempt("wifi", 0) to Fake(3_000), attempt("usb", 1) to Fake(10)), grace = 200)
        assertEquals("usb", won?.link)
        assertTrue("did not wait for the slow link", System.currentTimeMillis() - start < 2_000)
    }

    @Test fun failingPreferredLinkDoesNotDelayTheRest() {
        val start = System.currentTimeMillis()
        val won = race(mapOf(attempt("wifi", 0) to Fake(30, ok = false), attempt("usb", 1) to Fake(10)), grace = 5_000)
        assertEquals("usb", won?.link)
        assertTrue(System.currentTimeMillis() - start < 2_000)
    }

    @Test fun nothingOpensMeansNull() {
        assertNull(race(mapOf(attempt("wifi", 0) to Fake(10, ok = false), attempt("usb", 1) to Fake(10, ok = false))))
        assertNull(runBlocking { LinkRace.run<String>(emptyList(), { 0 }, { null }, {}) })
    }

    @Test fun timeoutCountsAsFailure() {
        val won = race(mapOf(attempt("wifi", 0, timeoutMs = 50) to Fake(5_000), attempt("relay", 1) to Fake(100)))
        assertEquals("relay", won?.link)
    }

    @Test fun startDelayGivesDirectLinksAHeadStart() {
        val won = race(mapOf(attempt("usb", 0) to Fake(50), attempt("relay", 1, startDelayMs = 1_000) to Fake(0)))
        assertEquals("usb", won?.link)
    }

    @Test fun cancellingTheRaceClosesWhatAlreadyOpened() {
        runBlocking {
            val race = async {
                LinkRace.run(
                    listOf(attempt("wifi", 0), attempt("usb", 1)),
                    graceFor = { 10_000 },
                    open = { a -> if (a.label == "usb") a.label else { delay(60_000); a.label } },
                    close = { closed.add(it) },
                )
            }
            delay(200)
            race.cancel()
            try { race.await() } catch (_: CancellationException) {}
        }
        assertEquals(listOf("usb"), closed)
    }
}
