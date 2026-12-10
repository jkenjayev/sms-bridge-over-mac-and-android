package uz.bellissimo.smsbridge

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.provider.Settings
import android.telephony.TelephonyManager
import android.widget.Toast
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import okio.ByteString.Companion.toByteString
import org.json.JSONObject
import java.util.concurrent.TimeUnit

/**
 * Keeps the link to the Mac alive over the link the user selected (Wi-Fi, USB or Bluetooth),
 * falling back to the others and finally the relay (see [ConnectionPlan]).
 * Runs as a "remoteMessaging" foreground service, the type Android defines for
 * continuing text messages on another device.
 */
class BridgeService : Service() {

    companion object {
        private const val NOTIFICATION_ID = 1
        private const val CHANNEL_ID = "bridge"
        private const val OUTBOX_CAPACITY = 200
        private const val SEEN_CAPACITY = 2048
        private const val PING_INTERVAL_MS = 30_000L
        /** How long Bluetooth waits for the Mac to connect before the other links get a turn. */
        private const val BLUETOOTH_WAIT_MS = 20_000L

        private val _linkMode = MutableStateFlow(LinkMode.WIFI)
        val linkMode: StateFlow<LinkMode> = _linkMode

        /** Saves the user's choice; a running service switches to it at once. */
        fun selectLink(context: Context, mode: LinkMode) {
            LinkPrefs(context).save(mode)
            _linkMode.value = mode
        }

        fun loadLink(context: Context) {
            _linkMode.value = LinkPrefs(context).load()
        }

        private val _status = MutableStateFlow("Not paired")
        val status: StateFlow<String> = _status

        /** True when waiting has gone on long enough that re-pairing is the likely fix. */
        private val _needsRepair = MutableStateFlow(false)
        val needsRepair: StateFlow<Boolean> = _needsRepair

        fun ensureRunning(context: Context) {
            try {
                ContextCompat.startForegroundService(context, Intent(context, BridgeService::class.java))
            } catch (e: Exception) {
                // Android may block starting from the background. Queued SMS are sent
                // the next time the service runs (open the app, or after reboot).
                _status.value = "Paused by Android. Open SMS Bridge to reconnect."
            }
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, BridgeService::class.java))
            _status.value = "Not paired"
            _needsRepair.value = false
        }
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val client = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .pingInterval(25, TimeUnit.SECONDS)
        .build()
    private lateinit var store: SecureStore
    private lateinit var sender: SmsSender
    @Volatile private var pairing: StoredPairing? = null
    private var discovery: LanDiscovery? = null
    private val callTracker = CallTracker { BridgeCrypto.b64(BridgeCrypto.randomBytes(12)) }
    private lateinit var callControl: CallControl
    private val phoneStateReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action != TelephonyManager.ACTION_PHONE_STATE_CHANGED) return
            @Suppress("DEPRECATION")
            val number = intent.getStringExtra(TelephonyManager.EXTRA_INCOMING_NUMBER)
            val update = synchronized(callTracker) { callTracker.onPhoneState(intent.getStringExtra(TelephonyManager.EXTRA_STATE), number) } ?: return
            scope.launch {
                val name = update.address?.let { Contacts.nameFor(this@BridgeService, it) }
                sendLive(Envelopes.callState(update, name))
            }
        }
    }

    /** The open link to the Mac, whichever kind it is. */
    private interface ActiveLink {
        fun send(bytes: ByteArray): Boolean
        fun close()
    }

    @Volatile private var link: ActiveLink? = null
    private var loopJob: Job? = null
    private val advisor = LinkAdvisor(System.currentTimeMillis())
    private val outbox = ArrayDeque<ByteArray>()
    private val seen = LinkedHashSet<String>()

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        store = SecureStore(this)
        loadLink(this)
        createChannel()
        val type = if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_REMOTE_MESSAGING else 0
        ServiceCompat.startForeground(this, NOTIFICATION_ID, notification("Starting…"), type)
        sender = SmsSender(this) { requestId, ok, error -> enqueue(Envelopes.sendResult(requestId, ok, error)) }
        sender.start()
        callControl = CallControl(this)
        ContextCompat.registerReceiver(
            this, phoneStateReceiver, IntentFilter(TelephonyManager.ACTION_PHONE_STATE_CHANGED), ContextCompat.RECEIVER_NOT_EXPORTED,
        )
        Inbox.listener = { scope.launch { drainInbox() } }
        ClipBridge.sender = { text -> sendLive(Envelopes.clipboardText(text)) }
        // Switching links in the app drops the current one; the loop then starts with the new choice.
        scope.launch { linkMode.drop(1).collect { link?.close() } }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (loopJob == null) {
            val stored = store.load()
            if (stored == null) {
                setStatus("Not paired")
                stopSelf()
                return START_NOT_STICKY
            }
            pairing = stored
            discovery = LanDiscovery(this, stored.lanTag).also { it.start() }
            loopJob = scope.launch { connectionLoop() }
        }
        scope.launch { drainInbox() }
        return START_STICKY
    }

    override fun onDestroy() {
        Inbox.listener = null
        ClipBridge.sender = null
        link?.close()
        discovery?.stop()
        sender.stop()
        runCatching { unregisterReceiver(phoneStateReceiver) }
        scope.cancel()
        super.onDestroy()
    }

    // ---------- outgoing ----------

    private fun drainInbox() {
        for (sms in Inbox.drain()) {
            val name = Contacts.nameFor(this, sms.address)
            enqueue(Envelopes.smsReceived(sms.address, name, sms.body, sms.receivedAt))
        }
    }

    /** Encrypts and queues a message; it is sent once the Mac has confirmed pairing. */
    private fun enqueue(json: String) {
        val p = pairing ?: return
        val sealed = Frames.sealed(BridgeCrypto.seal(p.sessionKey, json.toByteArray(), BridgeCrypto.aad(p.pid)))
        synchronized(outbox) {
            if (outbox.size >= OUTBOX_CAPACITY) outbox.removeFirst()
            outbox.addLast(sealed)
        }
        flush()
    }

    /**
     * Sends right now or not at all, and says which. Call updates go stale in seconds, so they
     * are never queued: a "ringing" that arrives after the call ended would only confuse the Mac.
     * Clipboard text is not queued either: the user is told at once that the Mac is not connected.
     */
    private fun sendLive(json: String): Boolean {
        val p = pairing ?: return false
        if (!p.confirmed) return false
        val sealed = Frames.sealed(BridgeCrypto.seal(p.sessionKey, json.toByteArray(), BridgeCrypto.aad(p.pid)))
        return link?.send(sealed) == true
    }

    private fun flush() {
        val active = link ?: return
        if (pairing?.confirmed != true) return
        synchronized(outbox) {
            while (outbox.isNotEmpty()) {
                if (!active.send(outbox.first())) break
                outbox.removeFirst()
            }
        }
    }

    // ---------- connection ----------

    private suspend fun connectionLoop() {
        var backoff = 1_000L
        while (scope.isActive) {
            val p = pairing ?: return
            val lan = discovery?.endpoint?.value
            val selected = linkMode.value
            val attempts = ConnectionPlan.attempts(selected, lan?.host, lan?.port ?: p.port, p.port, p.lanTag, p.relayUrl, p.pid)
            val connected = attempts.any { attempt ->
                if (attempt.url == null) runBluetoothSession(p) else runSession(attempt.label, attempt.url)
            }
            if (connected) {
                backoff = 1_000L
            } else {
                reportWaiting(
                    p,
                    if (selected == LinkMode.BLUETOOTH && !BleLink.hasPermission(this)) {
                        "Bluetooth permission is needed. Open SMS Bridge and allow it."
                    } else if (lan == null) {
                        "Looking for ${p.macName} over ${selected.label}…"
                    } else {
                        "Can't reach ${p.macName}. Retrying…"
                    },
                )
                // Wake early if the Mac shows up on Wi-Fi while we wait.
                if (lan == null) withTimeoutOrNull(backoff) { discovery?.endpoint?.first { it != null } } else delay(backoff)
                backoff = (backoff * 2).coerceAtMost(60_000L)
            }
        }
    }

    /** Returns false if the connection never opened; otherwise suspends until it closes. */
    private suspend fun runSession(label: String, url: String): Boolean {
        val opened = CompletableDeferred<Boolean>()
        val closed = CompletableDeferred<Unit>()
        val ws = client.newWebSocket(Request.Builder().url(url).build(), object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) { opened.complete(true) }
            override fun onMessage(webSocket: WebSocket, bytes: ByteString) { handleFrame(bytes.toByteArray()) }
            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) { webSocket.close(1000, null) }
            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                opened.complete(false); closed.complete(Unit)
            }
            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                // The Mac's Wi-Fi server answers 404 when the URL tag doesn't match its pairing.
                if (ConnectionPlan.isDirect(label) && response?.code == 404) advisor.onRejected()
                opened.complete(false); closed.complete(Unit)
            }
        })
        if (withTimeoutOrNull(12_000) { opened.await() } != true) {
            ws.cancel()
            return false
        }
        link = object : ActiveLink {
            override fun send(bytes: ByteArray) = ws.send(bytes.toByteString())
            override fun close() { ws.close(1000, "switching link") }
        }
        onConnected(label) { ws.send(it.toByteString()) }
        coroutineScope {
            val pinger = launch {
                while (true) {
                    delay(PING_INTERVAL_MS)
                    if (pairing?.confirmed == true) enqueue(Envelopes.ping())
                }
            }
            // On the relay, switch to Wi-Fi as soon as the Mac shows up on the local network.
            val upgrader = if (label == "relay") launch {
                discovery?.endpoint?.first { it != null }
                ws.close(1000, "switching to Wi-Fi")
            } else null
            closed.await()
            pinger.cancel()
            upgrader?.cancel()
        }
        link = null
        return true
    }

    /** Advertises over Bluetooth LE and serves the Mac until it disconnects. False if no Mac connected. */
    private suspend fun runBluetoothSession(p: StoredPairing): Boolean {
        val ble = BleLink(this, BridgeCrypto.bleTag(p.token))
        ble.onFrame = { handleFrame(it) }
        link = object : ActiveLink {
            override fun send(bytes: ByteArray) = ble.send(bytes)
            override fun close() = ble.close()
        }
        setStatus("Waiting for ${p.macName} over Bluetooth…")
        if (!ble.open(BLUETOOTH_WAIT_MS)) {
            link = null
            return false
        }
        onConnected(ConnectionPlan.BLUETOOTH) { ble.send(it) }
        coroutineScope {
            val pinger = launch {
                while (true) {
                    delay(PING_INTERVAL_MS)
                    if (pairing?.confirmed == true) enqueue(Envelopes.ping())
                }
            }
            ble.awaitClosed()
            pinger.cancel()
        }
        ble.close()
        link = null
        return true
    }

    private fun onConnected(label: String, sendRaw: (ByteArray) -> Boolean) {
        val p = pairing ?: return
        if (p.confirmed) {
            markLinked()
            setStatus("Connected to ${p.macName} over $label")
            enqueue(Envelopes.ping())
        } else {
            setStatus("Pairing with ${p.macName}…")
            val phonePublic = BridgeCrypto.publicFromSecret(p.phoneSecret)
            val proof = BridgeCrypto.pairingProof(p.token, phonePublic)
            sendRaw(Frames.pairRequest(phonePublic, deviceName(), proof))
        }
    }

    // ---------- incoming ----------

    private fun handleFrame(bytes: ByteArray) {
        if (bytes.size > Frames.MAX_FRAME_LEN || bytes.isEmpty() || bytes[0] != Frames.KIND_SEALED) return
        val p = pairing ?: return
        val plaintext = runCatching {
            BridgeCrypto.open(p.sessionKey, bytes.copyOfRange(1, bytes.size), BridgeCrypto.aad(p.pid))
        }.getOrNull() ?: return
        val json = runCatching { JSONObject(String(plaintext)) }.getOrNull() ?: return
        val id = json.optString("id")
        val ts = json.optLong("ts")
        val now = System.currentTimeMillis()
        if (id.isEmpty() || ts < now - Envelopes.MAX_AGE_MS || ts > now + Envelopes.MAX_FUTURE_SKEW_MS) return
        synchronized(seen) {
            if (!seen.add(id)) return
            if (seen.size > SEEN_CAPACITY) seen.remove(seen.first())
        }
        when (json.optString("type")) {
            "pair_ok" -> {
                val confirmed = p.copy(confirmed = true, macName = json.optString("mac_name", p.macName).take(40))
                store.save(confirmed)
                pairing = confirmed
                markLinked()
                setStatus("Connected to ${confirmed.macName}")
                flush()
            }
            "send_sms" -> sender.send(
                json.optString("request_id"),
                json.optString("address"),
                json.optString("body"),
            )
            "call_action" -> handleCallAction(json.optString("action"), json.optString("address"))
            "clipboard_text" -> ClipText.shareable(json.optString("text"))?.let { putOnClipboard(it) }
            "ping" -> enqueue(Envelopes.pong())
            else -> {}
        }
    }

    /** The Mac asked to answer, decline, end or dial. Checked against the real call state first. */
    private fun handleCallAction(action: String, address: String) {
        when (action) {
            "answer" -> if (synchronized(callTracker) { callTracker.isRinging }) callControl.answer()
            "decline", "hangup" -> if (synchronized(callTracker) { callTracker.isLive }) callControl.hangup()
            "dial" -> {
                val number = address.filterNot { it == ' ' || it == '-' || it == '(' || it == ')' }
                if (synchronized(callTracker) { callTracker.isLive } || !CallControl.NUMBER.matches(number)) return
                synchronized(callTracker) { callTracker.expectOutgoing(number) }
                callControl.dial(number)
            }
        }
    }

    /** Text copied on the Mac. Writing the clipboard is allowed in the background; reading is not. */
    private fun putOnClipboard(text: String) {
        ContextCompat.getMainExecutor(this).execute {
            val clipboard = getSystemService(ClipboardManager::class.java) ?: return@execute
            clipboard.setPrimaryClip(ClipData.newPlainText("From Mac", text))
            // Android 13 and later show their own "Copied" confirmation.
            if (Build.VERSION.SDK_INT < 33) Toast.makeText(this, "Copied from Mac", Toast.LENGTH_SHORT).show()
        }
    }

    // ---------- status & notification ----------

    private fun deviceName(): String =
        Settings.Global.getString(contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL

    private fun markLinked() {
        advisor.onLinked(System.currentTimeMillis())
        _needsRepair.value = false
    }

    /** Shows the default waiting text, or a re-pair hint once waiting has gone on too long. */
    private fun reportWaiting(p: StoredPairing, defaultText: String) {
        val advice = advisor.advice(p.confirmed, p.macName, System.currentTimeMillis(), defaultText)
        _needsRepair.value = advice.needsRepair
        setStatus(advice.text)
    }

    private fun setStatus(text: String) {
        _status.value = text
        getSystemService(NotificationManager::class.java).notify(NOTIFICATION_ID, notification(text))
    }

    private fun createChannel() {
        val channel = NotificationChannel(CHANNEL_ID, "Connection to Mac", NotificationManager.IMPORTANCE_LOW)
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
    }

    private fun notification(text: String): Notification {
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        return Notification.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_notify_chat)
            .setContentTitle("SMS Bridge")
            .setContentText(text)
            .setContentIntent(open)
            .setOngoing(true)
            .build()
    }
}
