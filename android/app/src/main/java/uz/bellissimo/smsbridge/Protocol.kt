package uz.bellissimo.smsbridge

import org.json.JSONObject

/** Mirror of crates/bridge-core/src/frame.rs and protocol.rs. */
object Frames {
    const val KIND_PAIR_REQUEST: Byte = 0x01
    const val KIND_SEALED: Byte = 0x02
    const val MAX_FRAME_LEN = 64 * 1024

    fun pairRequest(phonePub: ByteArray, deviceName: String, proof: ByteArray): ByteArray {
        val json = JSONObject()
            .put("phone_pub", BridgeCrypto.b64(phonePub))
            .put("device_name", deviceName.take(120))
            .put("proof", BridgeCrypto.b64(proof))
        return byteArrayOf(KIND_PAIR_REQUEST) + json.toString().toByteArray()
    }

    fun sealed(body: ByteArray): ByteArray = byteArrayOf(KIND_SEALED) + body
}

object Envelopes {
    const val MAX_AGE_MS = 24L * 60 * 60 * 1000
    const val MAX_FUTURE_SKEW_MS = 5L * 60 * 1000

    private fun base(type: String) = JSONObject()
        .put("id", BridgeCrypto.b64(BridgeCrypto.randomBytes(16)))
        .put("ts", System.currentTimeMillis())
        .put("type", type)

    fun smsReceived(address: String, contactName: String?, body: String, receivedAt: Long): String =
        base("sms_received")
            .put("address", address)
            .apply { if (contactName != null) put("contact_name", contactName) }
            .put("body", body)
            .put("received_at", receivedAt)
            .toString()

    fun sendResult(requestId: String, ok: Boolean, error: String?): String =
        base("send_result")
            .put("request_id", requestId)
            .put("ok", ok)
            .apply { if (error != null) put("error", error) }
            .toString()

    fun callState(update: CallUpdate, contactName: String?): String =
        base("call_state")
            .put("call_id", update.callId)
            .put("phase", update.phase.wire)
            .put("incoming", update.incoming)
            .apply {
                if (update.address != null) put("address", update.address)
                if (contactName != null) put("contact_name", contactName)
            }
            .toString()

    /** Short copied text for the Mac's clipboard (see [ClipText]). */
    fun clipboardText(text: String): String =
        base("clipboard_text").put("text", text).toString()

    /** Confirms that the message with id [ackId] arrived (see [Outbox]). */
    fun ack(ackId: String): String = base("ack").put("ack_id", ackId).toString()

    fun ping(): String = base("ping").toString()
    fun pong(): String = base("pong").toString()
}

/** Contents of the Mac's QR code. Validated strictly because it comes from a camera. */
data class PairingQr(
    val pid: String,
    val macPublic: ByteArray,
    val token: ByteArray,
    val relayUrl: String,
    val port: Int,
    val macName: String,
) {
    companion object {
        private val PID = Regex("^[A-Za-z0-9_-]{16,64}$")

        fun parse(text: String): PairingQr {
            val json = try { JSONObject(text) } catch (e: Exception) { throw IllegalArgumentException("Not an SMS Bridge code") }
            require(json.optInt("v") == 1) { "This code is from a different version of SMS Bridge" }
            val pid = json.getString("pid")
            require(PID.matches(pid)) { "Invalid code" }
            val macPublic = BridgeCrypto.unb64(json.getString("mpk"))
            val token = BridgeCrypto.unb64(json.getString("tok"))
            require(macPublic.size == 32 && token.size == 32) { "Invalid code" }
            val relay = json.optString("relay", "").trimEnd('/')
            require(relay.isEmpty() || relay.startsWith("wss://") || relay.startsWith("ws://localhost:") || relay.startsWith("ws://127.0.0.1:")) {
                "Relay must use wss://"
            }
            val port = json.optInt("port", 48484)
            require(port in 1..65535) { "Invalid code" }
            return PairingQr(pid, macPublic, token, relay, port, json.optString("name", "Mac").take(40))
        }
    }
}
