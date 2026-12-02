package uz.bellissimo.smsbridge

import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.telephony.SmsManager
import androidx.core.content.ContextCompat

/**
 * Sends SMS on behalf of the Mac and reports the real outcome once every part
 * has been handed to the radio (not just "submitted").
 */
class SmsSender(private val context: Context, private val onResult: (requestId: String, ok: Boolean, error: String?) -> Unit) {
    private val pending = mutableMapOf<String, Pending>()
    private data class Pending(var remaining: Int, var failed: String?)

    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(ctx: Context, intent: Intent) {
            val requestId = intent.getStringExtra(EXTRA_REQUEST_ID) ?: return
            val outcome = synchronized(pending) {
                val p = pending[requestId] ?: return
                if (resultCode != Activity.RESULT_OK && p.failed == null) p.failed = "radio error $resultCode"
                p.remaining--
                if (p.remaining > 0) return
                pending.remove(requestId)
                p
            }
            onResult(requestId, outcome.failed == null, outcome.failed)
        }
    }

    fun start() {
        ContextCompat.registerReceiver(context, receiver, IntentFilter(ACTION_SENT), ContextCompat.RECEIVER_NOT_EXPORTED)
    }

    fun stop() {
        runCatching { context.unregisterReceiver(receiver) }
    }

    fun send(requestId: String, address: String, body: String) {
        val cleaned = address.filterNot { it == ' ' || it == '-' || it == '(' || it == ')' }
        if (!PHONE.matches(cleaned) || body.isBlank() || body.length > MAX_CHARS || requestId.length > 64) {
            onResult(requestId, false, "rejected by phone: invalid number or text")
            return
        }
        try {
            val sms: SmsManager = if (android.os.Build.VERSION.SDK_INT >= 31) {
                context.getSystemService(SmsManager::class.java)
            } else {
                @Suppress("DEPRECATION")
                SmsManager.getDefault()
            }
            val parts = sms.divideMessage(body)
            synchronized(pending) { pending[requestId] = Pending(parts.size, null) }
            val intents = ArrayList(parts.indices.map { index ->
                val intent = Intent(ACTION_SENT).setPackage(context.packageName).putExtra(EXTRA_REQUEST_ID, requestId)
                PendingIntent.getBroadcast(
                    context,
                    (requestId.hashCode() * 31) + index,
                    intent,
                    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                )
            })
            sms.sendMultipartTextMessage(cleaned, null, parts, intents, null)
        } catch (e: Exception) {
            synchronized(pending) { pending.remove(requestId) }
            onResult(requestId, false, e.javaClass.simpleName)
        }
    }

    private companion object {
        const val ACTION_SENT = "uz.bellissimo.smsbridge.SMS_SENT"
        const val EXTRA_REQUEST_ID = "request_id"
        const val MAX_CHARS = 1600
        val PHONE = Regex("^\\+?[0-9]{3,20}$")
    }
}
