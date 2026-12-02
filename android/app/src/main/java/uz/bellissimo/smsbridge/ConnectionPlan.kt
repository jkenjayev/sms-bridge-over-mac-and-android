package uz.bellissimo.smsbridge

/**
 * The links to try, in order. The link the user selected goes first, then the others as a fallback
 * (Wi-Fi, USB), and finally the relay if one is configured.
 *
 * Bluetooth waits for the Mac to connect, so it is tried only when selected; as a fallback it
 * would keep the radio advertising on every cycle and needs a permission the user may not have granted.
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

    /** [url] is null for Bluetooth, which is not a WebSocket URL. */
    data class Attempt(val label: String, val url: String?)

    fun attempts(
        selected: LinkMode,
        lanHost: String?,
        lanPort: Int,
        usbPort: Int,
        lanTag: String,
        relayUrl: String,
        pid: String,
    ): List<Attempt> {
        val wifi = lanHost?.let { Attempt(WIFI, "ws://$it:$lanPort/ws/$lanTag") }
        val usb = Attempt(USB, "ws://127.0.0.1:$usbPort/ws/$lanTag")
        val bluetooth = Attempt(BLUETOOTH, null)
        val first = when (selected) {
            LinkMode.WIFI -> wifi
            LinkMode.USB -> usb
            LinkMode.BLUETOOTH -> bluetooth
        }
        return buildList {
            first?.let(::add)
            wifi?.let { if (it != first) add(it) }
            if (usb != first) add(usb)
            if (relayUrl.isNotEmpty()) add(Attempt(RELAY, "$relayUrl/ws/$pid?role=phone"))
        }
    }

    /** Labels whose server is the Mac's own Wi-Fi server, which answers 404 to an unknown tag. */
    fun isDirect(label: String): Boolean = label == WIFI || label == USB
}
