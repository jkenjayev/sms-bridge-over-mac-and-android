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
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import android.os.IBinder
import android.provider.Settings
import android.telephony.TelephonyManager
import android.widget.Toast
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import kotlinx.coroutines.CancellationException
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
import kotlinx.coroutines.flow.filterNotNull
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
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import kotlin.random.Random

/**
 * Keeps the link to the Mac alive. All usable links are opened at once and the best one that
 * opens is kept (see [ConnectionPlan] and [LinkRace]); while on a lesser link, a better one is
 * looked for in the background and switched to without dropping messages. Network changes
 * wake the loop at once. Messages that must not be lost wait in the [Outbox] until the Mac
 * acknowledges them.
 * Runs as a "remoteMessaging" foreground service, the type Android defines for
 * continuing text messages on another device.
 */
class BridgeService : Service() {

    companion object {
        private const val NOTIFICATION_ID = 1
        private const val CHANNEL_ID = "bridge"
        private const val SEEN_CAPACITY = 2048
        private const val PING_INTERVAL_MS = 30_000L
        /** How often unacknowledged messages are checked for resending. */
        private const val RESEND_TICK_MS = 2_000L
        /**
         * WebSocket ping. OkHttp fails the link when a pong is missing by the next ping, so a dead
         * link (Wi-Fi gone, Mac asleep) is noticed within about 30 s instead of a minute.
         */
        private const val WS_PING_SECONDS = 15L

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

        /** The phase behind [status], with timings for the screen's spinner and countdown. */
        private val _state = MutableStateFlow(LinkState())
        val state: StateFlow<LinkState> = _state

        private val retryRequests = MutableStateFlow(0)

        /** "Try now" on the screen: skips the wait before the next connect attempt. */
        fun retryNow() {
            retryRequests.value = retryRequests.value + 1
        }

        /** Moves to [phase], keeping when it began if it is the same phase. */
        private fun enterPhase(phase: LinkPhase, retryAtMs: Long = 0) {
            val current = _state.value
            val since = if (current.phase == phase && current.sinceMs > 0) current.sinceMs else System.currentTimeMillis()
            _state.value = LinkState(phase, since, retryAtMs)
        }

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
                enterPhase(LinkPhase.PROBLEM)
            }
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, BridgeService::class.java))
            _status.value = "Not paired"
            _needsRepair.value = false
            enterPhase(LinkPhase.NOT_PAIRED)
        }
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val client = OkHttpClient.Builder()
        .connectTimeout(ConnectionPlan.RELAY_TIMEOUT_MS, TimeUnit.MILLISECONDS)
        .pingInterval(WS_PING_SECONDS, TimeUnit.SECONDS)
        .build()
    /** Wi-Fi and USB answer at once when reachable, so they get a short connect timeout. */
    private val directClient = client.newBuilder()
        .connectTimeout(ConnectionPlan.DIRECT_TIMEOUT_MS, TimeUnit.MILLISECONDS)
        .build()
    private lateinit var linkPrefs: LinkPrefs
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

    /** An open link to the Mac, whichever kind it is. */
    private class OpenLink(
        val label: String,
        private val sendBytes: (ByteArray) -> Boolean,
        private val closeLink: () -> Unit,
    ) {
        /** Completes when the link closed, whoever closed it. */
        val closed = CompletableDeferred<Unit>()
        fun send(bytes: ByteArray): Boolean = !closed.isCompleted && sendBytes(bytes)
        /** Returns at once; a dead peer must not hold up the switch to another link. */
        fun close() {
            closed.complete(Unit)
            runCatching(closeLink)
        }
    }

    @Volatile private var link: OpenLink? = null
    private var loopJob: Job? = null
    private val advisor = LinkAdvisor(System.currentTimeMillis())
    private val outbox = Outbox()
    private val seen = LinkedHashSet<String>()
    /** Bumped on every network or discovery change; waits end early when it moves. */
    private val wake = MutableStateFlow(0)
    private var networkCallback: ConnectivityManager.NetworkCallback? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        store = SecureStore(this)
        linkPrefs = LinkPrefs(this)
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
        scope.launch { linkMode.drop(1).collect { link?.close(); wakeUp() } }
        scope.launch { retryRequests.drop(1).collect { wakeUp() } }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (loopJob == null) {
            val stored = store.load()
            if (stored == null) {
                setStatus("Not paired", LinkPhase.NOT_PAIRED)
                stopSelf()
                return START_NOT_STICKY
            }
            pairing = stored
            val lan = LanDiscovery(this, stored.lanTag).also { it.start() }
            discovery = lan
            // A newly found Mac address is worth a connect attempt (or an upgrade) right away.
            scope.launch { lan.endpoint.filterNotNull().collect { wakeUp() } }
            watchNetwork()
            loopJob = scope.launch { connectionLoop() }
        }
        scope.launch { drainInbox() }
        return START_STICKY
    }

    override fun onDestroy() {
        Inbox.listener = null
        ClipBridge.sender = null
        link?.close()
        networkCallback?.let { cb -> runCatching { getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(cb) } }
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

    /**
     * Encrypts and queues a message; it is sent once the Mac has confirmed pairing. SMS and send
     * results stay queued until the Mac acknowledges them (see [Outbox]).
     */
    private fun enqueue(json: String) {
        val p = pairing ?: return
        val envelope = JSONObject(json)
        val sealed = Frames.sealed(BridgeCrypto.seal(p.sessionKey, json.toByteArray(), BridgeCrypto.aad(p.pid)))
        outbox.add(envelope.getString("id"), sealed, Outbox.needsAck(envelope.getString("type")), System.currentTimeMillis())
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

    /** Sends what is due. [newLink]: the link just opened, so everything unacknowledged goes again. */
    private fun flush(newLink: Boolean = false) {
        val active = link ?: return
        if (pairing?.confirmed != true) return
        synchronized(outbox) {
            val now = System.currentTimeMillis()
            for (entry in outbox.ready(now, newLink)) {
                if (!active.send(entry.frame)) break
                outbox.markSent(entry, now)
            }
        }
    }

    // ---------- connection ----------

    private suspend fun connectionLoop() {
        var failures = 0
        var next: LinkRace.Won<OpenLink>? = null
        while (scope.isActive) {
            val p = pairing ?: return
            val selected = linkMode.value
            if (next == null && selected == LinkMode.BLUETOOTH && BleLink.hasPermission(this)) {
                setStatus("Waiting for ${p.macName} over Bluetooth…", LinkPhase.CONNECTING)
            } else if (next == null && _state.value.phase != LinkPhase.PROBLEM) {
                enterPhase(LinkPhase.CONNECTING)
            }
            val won = next ?: race(p, selected, attempts(p, selected))
            next = null
            if (won != null) {
                val startedAt = System.currentTimeMillis()
                next = serve(p, won)
                val stable = System.currentTimeMillis() - startedAt >= ConnectionPlan.STABLE_SESSION_MS
                failures = if (stable || next != null) 0 else failures + 1
                if (next == null) setStatus("Reconnecting to ${p.macName}…", LinkPhase.CONNECTING)
                // A link that keeps dropping right after it opens backs off like a failed one.
                if (failures > 0) waitForChange(retryDelay(failures - 1))
                continue
            }
            val lan = discovery?.endpoint?.value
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
            // mDNS on Android sometimes stops answering; ask again every few failed rounds.
            if (lan == null && failures % 3 == 2) discovery?.restart()
            waitForChange(retryDelay(failures))
            failures++
        }
    }

    private fun retryDelay(failures: Int): Long = ConnectionPlan.retryDelayMs(failures, Random.nextInt(0, 1001))

    /** Waits [ms], or less if the network or the Mac's address changes meanwhile. */
    private suspend fun waitForChange(ms: Long) {
        val seenAt = wake.value
        val current = _state.value
        if (current.phase == LinkPhase.CONNECTING || current.phase == LinkPhase.PROBLEM) {
            _state.value = current.copy(retryAtMs = System.currentTimeMillis() + ms)
        }
        withTimeoutOrNull(ms) { wake.first { it != seenAt } }
        _state.value.let { if (it.retryAtMs != 0L) _state.value = it.copy(retryAtMs = 0) }
    }

    private fun wakeUp() {
        wake.value = wake.value + 1
    }

    private fun attempts(p: StoredPairing, selected: LinkMode): List<ConnectionPlan.Attempt> {
        val lan = discovery?.endpoint?.value
        val cached = linkPrefs.lastLan(p.lanTag)
        return ConnectionPlan.attempts(
            selected, lan?.host, lan?.port ?: p.port, p.port, p.lanTag, p.relayUrl, p.pid,
            cachedHost = cached?.host, cachedPort = cached?.port ?: p.port,
        )
    }

    private suspend fun race(p: StoredPairing, selected: LinkMode, attempts: List<ConnectionPlan.Attempt>): LinkRace.Won<OpenLink>? {
        val usable = attempts.filter { it.url != null || BleLink.hasPermission(this) }
        return LinkRace.run(
            usable,
            graceFor = { ConnectionPlan.graceMs(it, selected) },
            open = { attempt -> if (attempt.url == null) openBluetooth(p) else openWebSocket(attempt) },
            close = { it.close() },
        )
    }

    /** Opens a WebSocket; null if it could not. Cleans up when the race cancels it. */
    private suspend fun openWebSocket(attempt: ConnectionPlan.Attempt): OpenLink? {
        val url = attempt.url ?: return null
        val opened = CompletableDeferred<Boolean>()
        val open = AtomicReference<OpenLink?>(null)
        val dead = AtomicBoolean(false)
        val http = if (ConnectionPlan.isDirect(attempt.label)) directClient else client
        val ws = http.newWebSocket(Request.Builder().url(url).build(), object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) { opened.complete(true) }
            // Frames are handled whichever socket they arrive on; duplicates are dropped by id.
            override fun onMessage(webSocket: WebSocket, bytes: ByteString) { handleFrame(bytes.toByteArray()) }
            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) { webSocket.close(1000, null) }
            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                dead.set(true); opened.complete(false); open.get()?.closed?.complete(Unit)
            }
            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                // The Mac's Wi-Fi server answers 404 when the URL tag doesn't match its pairing.
                if (ConnectionPlan.isDirect(attempt.label) && response?.code == 404) advisor.onRejected()
                dead.set(true); opened.complete(false); open.get()?.closed?.complete(Unit)
            }
        })
        try {
            if (!opened.await()) {
                ws.cancel()
                return null
            }
        } catch (e: CancellationException) {
            ws.cancel()
            throw e
        }
        return OpenLink(
            attempt.label,
            sendBytes = { ws.send(it.toByteString()) },
            closeLink = {
                // A graceful close tells the Mac at once; cancel shortly after in case the peer is gone.
                ws.close(1000, "switching link")
                scope.launch { delay(2_000); ws.cancel() }
            },
        ).also { link ->
            open.set(link)
            // The socket may have died between onOpen and here.
            if (dead.get()) link.closed.complete(Unit)
        }
    }

    /** Advertises over Bluetooth LE until the Mac connects; null if it did not. */
    private suspend fun openBluetooth(p: StoredPairing): OpenLink? {
        val ble = BleLink(this, BridgeCrypto.bleTag(p.token))
        ble.onFrame = { handleFrame(it) }
        val connected = try {
            ble.open(ConnectionPlan.BLUETOOTH_TIMEOUT_MS)
        } catch (e: CancellationException) {
            ble.close()
            throw e
        }
        if (!connected) return null
        val link = OpenLink(ConnectionPlan.BLUETOOTH, sendBytes = { ble.send(it) }, closeLink = { ble.close() })
        scope.launch { ble.awaitClosed(); link.closed.complete(Unit) }
        return link
    }

    /**
     * Uses [won] until it closes. While it is not the best kind of link, looks for a better one
     * every [ConnectionPlan.UPGRADE_CHECK_MS] (and on network changes); if one opens, this link
     * is closed and the better one is returned so the caller continues on it without a gap.
     */
    private suspend fun serve(p: StoredPairing, won: LinkRace.Won<OpenLink>): LinkRace.Won<OpenLink>? {
        val open = won.link
        if (open.closed.isCompleted) return null
        link = open
        if (open.label == ConnectionPlan.WIFI && won.attempt.host != null) {
            linkPrefs.saveLastLan(p.lanTag, LanEndpoint(won.attempt.host, won.attempt.port))
        }
        onConnected(open.label) { open.send(it) }
        flush(newLink = true)
        var upgrade: LinkRace.Won<OpenLink>? = null
        coroutineScope {
            val pinger = launch {
                while (true) {
                    delay(PING_INTERVAL_MS)
                    if (pairing?.confirmed == true) enqueue(Envelopes.ping())
                }
            }
            val resender = launch {
                while (true) {
                    delay(RESEND_TICK_MS)
                    flush()
                }
            }
            val upgrader = launch {
                var wait = ConnectionPlan.FIRST_UPGRADE_CHECK_MS
                while (true) {
                    waitForChange(wait)
                    wait = ConnectionPlan.UPGRADE_CHECK_MS
                    val selected = linkMode.value
                    val better = ConnectionPlan.better(attempts(p, selected), open.label, selected)
                    if (better.isEmpty()) continue
                    val found = race(p, selected, better) ?: continue
                    if (open.closed.isCompleted) {
                        // Lost the old link meanwhile: the new one simply takes over.
                        upgrade = found
                        break
                    }
                    upgrade = found
                    open.close()
                    break
                }
            }
            open.closed.await()
            pinger.cancel()
            resender.cancel()
            upgrader.cancel()
        }
        open.close()
        link = null
        return upgrade
    }

    /** Wakes the loop on network changes, and drops a Wi-Fi link at once when Wi-Fi goes away. */
    private fun watchNetwork() {
        val connectivity = getSystemService(ConnectivityManager::class.java) ?: return
        val callback = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                discovery?.restart()
                wakeUp()
            }
            override fun onLost(network: Network) {
                // The socket is dead even though it may take a while to notice; don't wait for that.
                link?.takeIf { it.label == ConnectionPlan.WIFI }?.close()
                discovery?.restart()
                wakeUp()
            }
        }
        // Wi-Fi without internet access is still a LAN, so don't ask for the internet capability.
        val request = NetworkRequest.Builder()
            .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .build()
        runCatching { connectivity.registerNetworkCallback(request, callback) }
            .onSuccess { networkCallback = callback }
    }

    private fun onConnected(label: String, sendRaw: (ByteArray) -> Boolean) {
        val p = pairing ?: return
        if (p.confirmed) {
            markLinked()
            setStatus("Connected to ${p.macName} over $label", LinkPhase.CONNECTED)
            enqueue(Envelopes.ping())
        } else {
            setStatus("Pairing with ${p.macName}…", LinkPhase.PAIRING)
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
        val type = json.optString("type")
        // Acknowledge before the duplicate check: a resend means our last ack was lost.
        if (Outbox.needsAck(type)) sendLive(Envelopes.ack(id))
        synchronized(seen) {
            if (!seen.add(id)) return
            if (seen.size > SEEN_CAPACITY) seen.remove(seen.first())
        }
        when (type) {
            "ack" -> outbox.ack(json.optString("ack_id"))
            "pair_ok" -> {
                val confirmed = p.copy(confirmed = true, macName = json.optString("mac_name", p.macName).take(40))
                store.save(confirmed)
                pairing = confirmed
                markLinked()
                val over = link?.label?.let { " over $it" }.orEmpty()
                setStatus("Connected to ${confirmed.macName}$over", LinkPhase.CONNECTED)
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
        setStatus(advice.text, if (advice.needsRepair) LinkPhase.PROBLEM else LinkPhase.CONNECTING)
    }

    private fun setStatus(text: String, phase: LinkPhase) {
        _status.value = text
        enterPhase(phase)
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
