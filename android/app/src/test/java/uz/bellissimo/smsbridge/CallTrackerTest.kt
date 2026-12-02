package uz.bellissimo.smsbridge

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CallTrackerTest {
    private var n = 0
    private fun tracker() = CallTracker { "call${++n}" }

    @Test fun incomingCallAnsweredThenEnded() {
        val t = tracker()
        val ring = t.onPhoneState("RINGING", "+1234")!!
        assertEquals(CallPhase.RINGING, ring.phase)
        assertTrue(ring.incoming)
        assertEquals("+1234", ring.address)
        assertTrue(t.isRinging)
        val active = t.onPhoneState("OFFHOOK", null)!!
        assertEquals(CallPhase.ACTIVE, active.phase)
        assertEquals(ring.callId, active.callId)
        assertFalse(t.isRinging)
        assertTrue(t.isLive)
        assertEquals(CallPhase.ENDED, t.onPhoneState("IDLE", null)!!.phase)
        assertFalse(t.isLive)
    }

    @Test fun unansweredIncomingCallIsMissed() {
        val t = tracker()
        t.onPhoneState("RINGING", "+1234")
        assertEquals(CallPhase.MISSED, t.onPhoneState("IDLE", null)!!.phase)
    }

    @Test fun numberArrivingLateIsReportedOnce() {
        val t = tracker()
        val first = t.onPhoneState("RINGING", null)!!
        assertNull(first.address)
        val second = t.onPhoneState("RINGING", "+1234")!!
        assertEquals(first.callId, second.callId)
        assertEquals("+1234", second.address)
        assertNull(t.onPhoneState("RINGING", "+1234"))
        assertNull(t.onPhoneState("RINGING", null))
    }

    @Test fun outgoingCallUsesTheDialledNumber() {
        val t = tracker()
        t.expectOutgoing("+998901234567")
        val active = t.onPhoneState("OFFHOOK", null)!!
        assertFalse(active.incoming)
        assertEquals("+998901234567", active.address)
        assertEquals(CallPhase.ENDED, t.onPhoneState("IDLE", null)!!.phase)
        // The expectation is used up.
        assertNull(t.onPhoneState("OFFHOOK", null)!!.address)
    }

    @Test fun duplicateAndUnknownBroadcastsAreIgnored() {
        val t = tracker()
        assertNull(t.onPhoneState("IDLE", null))
        assertNull(t.onPhoneState("SOMETHING", null))
        t.onPhoneState("OFFHOOK", null)
        assertNull(t.onPhoneState("OFFHOOK", null))
        assertNull(t.onPhoneState(null, null))
    }

    @Test fun eachCallGetsItsOwnId() {
        val t = tracker()
        val a = t.onPhoneState("RINGING", "1")!!.callId
        t.onPhoneState("IDLE", null)
        assertTrue(a != t.onPhoneState("RINGING", "1")!!.callId)
    }
}
