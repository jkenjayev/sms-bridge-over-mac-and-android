package uz.bellissimo.smsbridge

/**
 * Sealed frames waiting to go to the Mac. No Android types, so it can be unit-tested.
 *
 * A WebSocket or Bluetooth send only queues bytes locally: if the link dies a moment later they
 * are gone, and before this change an incoming SMS could be lost that way. Messages that must
 * not be lost ([needsAck]) therefore stay here until the Mac acknowledges them: they go out again
 * on every new link and every [resendAfterMs] while unanswered. The Mac drops duplicates by id.
 *
 * Other messages (pings, pongs) are sent once and forgotten; if they wait too long they are
 * dropped, because a stale ping helps no one.
 */
class Outbox(
    private val capacity: Int = 200,
    private val resendAfterMs: Long = 8_000,
    private val bestEffortTtlMs: Long = 30_000,
    /** The Mac rejects messages older than a day, so there is no point keeping them longer. */
    private val reliableTtlMs: Long = Envelopes.MAX_AGE_MS - 60 * 60_000,
) {
    companion object {
        private val NEEDS_ACK = setOf("sms_received", "send_result", "send_sms")

        /** Mirrors `Payload::needs_ack` in bridge-core. */
        fun needsAck(type: String): Boolean = type in NEEDS_ACK
    }

    class Entry(val id: String, val frame: ByteArray, val reliable: Boolean, val createdMs: Long) {
        var lastSentMs: Long? = null
            internal set
    }

    private val entries = ArrayDeque<Entry>()

    @Synchronized fun add(id: String, frame: ByteArray, reliable: Boolean, nowMs: Long) {
        expire(nowMs)
        if (entries.size >= capacity) {
            val victim = entries.firstOrNull { !it.reliable } ?: entries.first()
            entries.remove(victim)
        }
        entries.addLast(Entry(id, frame, reliable, nowMs))
    }

    /**
     * What to send now, oldest first: everything not sent yet, plus reliable messages that have
     * waited [resendAfterMs] for an answer. With [newLink], every reliable message goes again.
     */
    @Synchronized fun ready(nowMs: Long, newLink: Boolean = false): List<Entry> {
        expire(nowMs)
        return entries.filter { e ->
            val sent = e.lastSentMs
            sent == null || (e.reliable && (newLink || nowMs - sent >= resendAfterMs))
        }
    }

    /** The link took the frame. Reliable messages wait for their ack; others are done. */
    @Synchronized fun markSent(entry: Entry, nowMs: Long) {
        if (entry.reliable) entry.lastSentMs = nowMs else entries.remove(entry)
    }

    /** The Mac confirmed [id]. Returns true if it was still waiting. */
    @Synchronized fun ack(id: String): Boolean = entries.removeAll { it.id == id }

    @Synchronized fun expire(nowMs: Long) {
        entries.removeAll { nowMs - it.createdMs >= if (it.reliable) reliableTtlMs else bestEffortTtlMs }
    }

    @Synchronized fun size(): Int = entries.size
}
