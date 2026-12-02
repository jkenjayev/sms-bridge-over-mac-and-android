package uz.bellissimo.smsbridge

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.provider.Telephony

/** Receives SMS from the system and hands them to the bridge. Never logs content or numbers. */
class SmsReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Telephony.Sms.Intents.SMS_RECEIVED_ACTION) return
        val parts = Telephony.Sms.Intents.getMessagesFromIntent(intent) ?: return
        // Long SMS arrive as several parts; join them per sender.
        parts.filterNotNull()
            .groupBy { it.displayOriginatingAddress.orEmpty() }
            .forEach { (address, messages) ->
                if (address.isEmpty()) return@forEach
                val body = messages.joinToString("") { it.displayMessageBody.orEmpty() }
                val receivedAt = messages.minOf { it.timestampMillis }
                Inbox.offer(IncomingSms(address, body, receivedAt))
            }
        if (SecureStore(context).load() != null) BridgeService.ensureRunning(context)
    }
}

data class IncomingSms(val address: String, val body: String, val receivedAt: Long)

/** In-process handoff from the receiver to the service. Bounded so a flood can't exhaust memory. */
object Inbox {
    private const val CAPACITY = 200
    private val queue = ArrayDeque<IncomingSms>()
    @Volatile var listener: (() -> Unit)? = null

    @Synchronized fun offer(sms: IncomingSms) {
        if (queue.size >= CAPACITY) queue.removeFirst()
        queue.addLast(sms)
        listener?.invoke()
    }

    @Synchronized fun drain(): List<IncomingSms> = queue.toList().also { queue.clear() }
}
