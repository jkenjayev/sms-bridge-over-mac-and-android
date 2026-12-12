package uz.bellissimo.smsbridge

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class StatusViewTest {
    private val now = 1_800_000_000_000L
    private val clock: (Long) -> String = { "14:02" }

    private fun view(phase: LinkPhase, since: Long = now, retryAt: Long = 0) =
        StatusView.of(LinkState(phase, since, retryAt), now, clock)

    @Test
    fun connectedShowsSinceWithoutSpinner() {
        val v = view(LinkPhase.CONNECTED)
        assertEquals(StatusView.Tone.OK, v.tone)
        assertFalse(v.spinner)
        assertEquals("Since 14:02", v.detail)
        assertFalse(v.canRetryNow)
    }

    @Test
    fun connectingSpinsAndCountsDownToTheNextTry() {
        val waiting = view(LinkPhase.CONNECTING, retryAt = now + 4_200)
        assertTrue(waiting.spinner)
        assertEquals("Next try in 5 s", waiting.detail)
        assertTrue("user can skip the wait", waiting.canRetryNow)

        val trying = view(LinkPhase.CONNECTING, retryAt = 0)
        assertTrue(trying.spinner)
        assertEquals("Trying now…", trying.detail)
        assertFalse(trying.canRetryNow)
    }

    @Test
    fun aRetryThatIsAboutToStartCountsAsTrying() {
        assertEquals("Trying now…", view(LinkPhase.CONNECTING, retryAt = now + 300).detail)
        assertEquals("Trying now…", view(LinkPhase.CONNECTING, retryAt = now - 1).detail)
    }

    @Test
    fun pairingSpinsAndSaysToKeepTheCodeOpen() {
        val v = view(LinkPhase.PAIRING)
        assertTrue(v.spinner)
        assertTrue(v.detail.contains("pairing code"))
    }

    @Test
    fun problemStopsTheSpinnerAndOffersARetry() {
        val v = view(LinkPhase.PROBLEM)
        assertEquals(StatusView.Tone.WARN, v.tone)
        assertFalse(v.spinner)
        assertTrue(v.canRetryNow)
    }

    @Test
    fun notPairedIsQuiet() {
        val v = view(LinkPhase.NOT_PAIRED)
        assertEquals(StatusView.Tone.IDLE, v.tone)
        assertFalse(v.spinner)
        assertEquals("", v.detail)
    }

    @Test
    fun secondsRoundUpAndSwitchToMinutes() {
        assertEquals("1 s", StatusView.seconds(0))
        assertEquals("1 s", StatusView.seconds(1))
        assertEquals("15 s", StatusView.seconds(14_001))
        assertEquals("1 min 5 s", StatusView.seconds(65_000))
    }
}
