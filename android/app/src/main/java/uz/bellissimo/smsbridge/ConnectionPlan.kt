package uz.bellissimo.smsbridge

/**
 * The links to try and how to try them. All attempts start at the same time and race
 * ([LinkRace]); the earlier an attempt is in the list, the more it is preferred. The link the
 * user selected comes first, then Wi-Fi (the address mDNS found, then the last address that
 * worked), USB, and the relay last.
 *
 * Why race instead of trying one by one: a Wi-Fi address that went stale costs a full connect
 * timeout, and before this change every fallback waited behind it, so a reconnect could take
 * tens of seconds. Racing makes the reconnect as fast as the fastest working link.
 *
 * Bluetooth waits for the Mac to connect, so it is tried only when selected; as a fallback it
 * would keep the radio advertising and needs a permission the user may not have granted.
 *
 * USB works through `adb reverse tcp:<port> tcp:<port>` on the Mac: the phone's own
 * 127.0.0.1:<port> is forwarded over the cable to the Mac's Wi-Fi server. Without that
 * forward nothing listens there and the attempt fails at once. All frames stay end-to-end
 * encrypted and the URL tag is bound to the pairing, so a stray local listener learns nothing.
 */
object ConnectionPlan {
    const val WIFI = "Wi-Fi"
    const val USB = "USB"
    const val BLUETOOTH = "Bluetooth"
    const val RELAY = "relay"

    /** Wi-Fi and USB answer within milliseconds when they work; longer means the address is wrong. */
    const val DIRECT_TIMEOUT_MS = 5_000L
    const val RELAY_TIMEOUT_MS = 12_000L
    /** How long Bluetooth waits for the Mac to connect. */
    const val BLUETOOTH_TIMEOUT_MS = 20_000L
    /** The relay starts this much later, so a working direct link wins without a relay round trip. */
    const val RELAY_HEAD_START_MS = 1_500L

    /** After a less preferred link opens, how long to wait for the selected one to open too. */
    const val SELECTED_GRACE_MS = 2_500L
    /** How long to wait for any other more preferred link. */
    const val OTHER_GRACE_MS = 300L

    /** While on a link that is not the best one, how often to look for a better one. */
    const val UPGRADE_CHECK_MS = 30_000L
    /** The first look for a better link comes soon after connecting, so a slow selected link
     *  (Bluetooth) takes over within seconds rather than after a full [UPGRADE_CHECK_MS]. */
    const val FIRST_UPGRADE_CHECK_MS = 1_000L
    /** A session shorter than this counts as a failure, so a flapping link backs off. */
    const val STABLE_SESSION_MS = 10_000L

    const val RECONNECT_MIN_MS = 1_000L
    const val RECONNECT_MAX_MS = 15_000L

    /**
     * One way to reach the Mac. [url] is null for Bluetooth, which is not a WebSocket URL.
     * [host] and [port] are set for Wi-Fi so a working address can be remembered.
     */
    data class Attempt(
        val label: String,
        val url: String?,
        val priority: Int,
        val startDelayMs: Long,
        val timeoutMs: Long,
        val host: String? = null,
        val port: Int = 0,
    )

    fun attempts(
        selected: LinkMode,
        lanHost: String?,
        lanPort: Int,
        usbPort: Int,
        lanTag: String,
        relayUrl: String,
        pid: String,
        cachedHost: String? = null,
        cachedPort: Int = lanPort,
    ): List<Attempt> {
        fun wifi(host: String, port: Int) =
            Attempt(WIFI, "ws://$host:$port/ws/$lanTag", 0, 0, DIRECT_TIMEOUT_MS, host, port)

        val found = lanHost?.let { wifi(it, lanPort) }
        val remembered = cachedHost?.let { wifi(it, cachedPort) }?.takeIf { it.url != found?.url }
        val usb = Attempt(USB, "ws://127.0.0.1:$usbPort/ws/$lanTag", 0, 0, DIRECT_TIMEOUT_MS)
        val bluetooth = Attempt(BLUETOOTH, null, 0, 0, BLUETOOTH_TIMEOUT_MS)

        val ordered = buildList {
            when (selected) {
                LinkMode.WIFI -> { found?.let(::add); remembered?.let(::add) }
                LinkMode.USB -> add(usb)
                LinkMode.BLUETOOTH -> add(bluetooth)
            }
            if (selected != LinkMode.WIFI) { found?.let(::add); remembered?.let(::add) }
            if (selected != LinkMode.USB) add(usb)
        }
        val direct = ordered.mapIndexed { i, a -> a.copy(priority = i) }
        if (relayUrl.isEmpty()) return direct
        val relay = Attempt(RELAY, "$relayUrl/ws/$pid?role=phone", direct.size, RELAY_HEAD_START_MS, RELAY_TIMEOUT_MS)
        return direct + relay
    }

    /**
     * How long to keep waiting for [attempt] once a less preferred link has already opened.
     * Bluetooth is not waited for: it needs the Mac to scan and connect, which takes seconds, so
     * the open link is used at once and Bluetooth takes over later without a gap (see `serve`).
     */
    fun graceMs(attempt: Attempt, selected: LinkMode): Long = when {
        attempt.label == BLUETOOTH -> OTHER_GRACE_MS
        attempt.label == selected.label -> SELECTED_GRACE_MS
        else -> OTHER_GRACE_MS
    }

    /**
     * How good a kind of link is, lower is better: the selected one, then Wi-Fi, USB and the relay.
     * Used to decide whether a link found later is worth switching to.
     */
    fun rank(label: String, selected: LinkMode): Int =
        listOf(selected.label, WIFI, USB, RELAY).distinct().indexOf(label).let { if (it < 0) Int.MAX_VALUE else it }

    /** The attempts worth switching to while connected over [currentLabel]. */
    fun better(attempts: List<Attempt>, currentLabel: String, selected: LinkMode): List<Attempt> {
        val current = rank(currentLabel, selected)
        return attempts.filter { rank(it.label, selected) < current }
    }

    /**
     * Wait after [failures] failed rounds in a row: doubles from 1 s up to 15 s, plus up to 25%
     * jitter ([jitterPermille] in 0..1000). Mirrors `reconnect_delay_ms` in bridge-core.
     */
    fun retryDelayMs(failures: Int, jitterPermille: Int): Long {
        val base = (RECONNECT_MIN_MS shl failures.coerceIn(0, 16)).coerceAtMost(RECONNECT_MAX_MS)
        return base + base * jitterPermille.coerceIn(0, 1000) / 4000
    }

    /** Labels whose server is the Mac's own Wi-Fi server, which answers 404 to an unknown tag. */
    fun isDirect(label: String): Boolean = label == WIFI || label == USB
}
