package uz.bellissimo.smsbridge

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class OutboxTest {
    private fun ids(entries: List<Outbox.Entry>) = entries.map { it.id }

    private fun sendAll(outbox: Outbox, now: Long, newLink: Boolean = false): List<String> =
        outbox.ready(now, newLink).onEach { outbox.markSent(it, now) }.map { it.id }

    @Test fun reliableMessagesWaitForTheAck() {
        val o = Outbox(resendAfterMs = 8_000)
        o.add("sms1", byteArrayOf(1), reliable = true, nowMs = 0)
        assertEquals(listOf("sms1"), sendAll(o, 0))
        assertEquals(emptyList<String>(), sendAll(o, 7_999))
        assertEquals("resent when unanswered", listOf("sms1"), sendAll(o, 8_000))
        assertTrue(o.ack("sms1"))
        assertFalse(o.ack("sms1"))
        assertEquals(0, o.size())
    }

    @Test fun aNewLinkGetsEveryUnacknowledgedMessageAgainInOrder() {
        val o = Outbox()
        o.add("a", byteArrayOf(1), true, 0)
        o.add("b", byteArrayOf(2), true, 0)
        sendAll(o, 0)
        assertEquals(listOf("a", "b"), sendAll(o, 1, newLink = true))
    }

    @Test fun pingsAreSentOnceAndForgotten() {
        val o = Outbox()
        o.add("ping", byteArrayOf(1), reliable = false, nowMs = 0)
        assertEquals(listOf("ping"), sendAll(o, 0))
        assertEquals(0, o.size())
        assertEquals(emptyList<String>(), sendAll(o, 60_000, newLink = true))
    }

    @Test fun staleUnsentPingsAreDroppedButSmsIsKept() {
        val o = Outbox(bestEffortTtlMs = 30_000, reliableTtlMs = 100_000)
        o.add("ping", byteArrayOf(1), false, 0)
        o.add("sms", byteArrayOf(2), true, 0)
        assertEquals(listOf("sms"), ids(o.ready(30_000)))
        assertEquals(emptyList<String>(), ids(o.ready(100_000)))
    }

    @Test fun whenFullPingsGoBeforeSms() {
        val o = Outbox(capacity = 2)
        o.add("sms1", byteArrayOf(1), true, 0)
        o.add("ping", byteArrayOf(2), false, 0)
        o.add("sms2", byteArrayOf(3), true, 0)
        assertEquals(listOf("sms1", "sms2"), ids(o.ready(0)))
        o.add("sms3", byteArrayOf(4), true, 0)
        assertEquals(listOf("sms2", "sms3"), ids(o.ready(0)))
    }

    @Test fun onlyTheRightMessagesNeedAnAck() {
        for (t in listOf("sms_received", "send_result", "send_sms")) assertTrue(t, Outbox.needsAck(t))
        for (t in listOf("ping", "pong", "ack", "call_state", "clipboard_text", "pair_ok", "")) assertFalse(t, Outbox.needsAck(t))
    }
}
