package uz.bellissimo.smsbridge

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LinkAdvisorTest {
    private val mac = "Test-Mac"
    private val minute = 60_000L

    @Test fun freshStartKeepsDefaultText() {
        val advisor = LinkAdvisor(startedAtMs = 0)
        val a = advisor.advice(confirmed = true, macName = mac, nowMs = 10_000, defaultText = "Looking…")
        assertEquals("Looking…", a.text)
        assertFalse(a.needsRepair)
    }

    @Test fun confirmedPairingNotFoundForThreeMinutesSuggestsRepair() {
        val advisor = LinkAdvisor(0)
        val before = advisor.advice(true, mac, 3 * minute - 1, "Looking…")
        assertFalse(before.needsRepair)
        val after = advisor.advice(true, mac, 3 * minute, "Looking…")
        assertTrue(after.needsRepair)
        assertTrue(after.text.contains("Test-Mac"))
        assertTrue(after.text.contains("3 min"))
    }

    @Test fun unconfirmedPairingTimesOutAfterTwoMinutes() {
        val advisor = LinkAdvisor(0)
        assertFalse(advisor.advice(false, mac, 2 * minute - 1, "Pairing…").needsRepair)
        val a = advisor.advice(false, mac, 2 * minute, "Pairing…")
        assertTrue(a.needsRepair)
        assertTrue(a.text.contains("Show pairing code"))
    }

    @Test fun rejectionSuggestsRepairImmediately() {
        val advisor = LinkAdvisor(0)
        advisor.onRejected()
        val a = advisor.advice(true, mac, 1_000, "Looking…")
        assertTrue(a.needsRepair)
        assertTrue(a.text.contains("doesn't recognise"))
    }

    @Test fun linkingResetsTimerAndRejection() {
        val advisor = LinkAdvisor(0)
        advisor.onRejected()
        advisor.onLinked(nowMs = 10 * minute)
        val a = advisor.advice(true, mac, 10 * minute + 1_000, "Connected")
        assertEquals("Connected", a.text)
        assertFalse(a.needsRepair)
        // The three-minute clock restarts from the link time, not from service start.
        assertTrue(advisor.advice(true, mac, 13 * minute, "Looking…").needsRepair)
    }

    @Test fun clockGoingBackwardsDoesNotCrashOrAlarm() {
        val advisor = LinkAdvisor(startedAtMs = 5 * minute)
        val a = advisor.advice(true, mac, nowMs = 0, defaultText = "Looking…")
        assertFalse(a.needsRepair)
    }
}
