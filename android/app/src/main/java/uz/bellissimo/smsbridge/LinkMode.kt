package uz.bellissimo.smsbridge

import android.content.Context

/** The links the user can choose between. The relay is not listed: it is only an automatic last resort. */
enum class LinkMode(val id: String, val label: String) {
    WIFI("wifi", "Wi-Fi"),
    USB("usb", "USB"),
    BLUETOOTH("bluetooth", "Bluetooth");

    companion object {
        /** Unknown or missing values fall back to Wi-Fi, the default on the Mac too. */
        fun parse(id: String?): LinkMode = entries.firstOrNull { it.id == id } ?: WIFI
    }
}

/** The selected link is not a secret, so it lives in plain preferences. */
class LinkPrefs(context: Context) {
    private val prefs = context.getSharedPreferences("smsbridge_link", Context.MODE_PRIVATE)

    fun load(): LinkMode = LinkMode.parse(prefs.getString(KEY, null))

    fun save(mode: LinkMode) {
        prefs.edit().putString(KEY, mode.id).apply()
    }

    /**
     * The Mac's last working Wi-Fi address, tried at once on the next connect because mDNS on
     * Android can take many seconds to answer. Stored with the pairing's LAN tag, so an address
     * from an earlier pairing is never used. A wrong address only costs one failed attempt: the
     * Mac's server checks the tag and every frame is end-to-end encrypted.
     */
    fun lastLan(lanTag: String): LanEndpoint? {
        val parts = prefs.getString(KEY_LAST_LAN, null)?.split('|') ?: return null
        if (parts.size != 3 || parts[0] != lanTag) return null
        val port = parts[2].toIntOrNull()?.takeIf { it in 1..65535 } ?: return null
        return parts[1].takeIf { it.isNotEmpty() }?.let { LanEndpoint(it, port) }
    }

    fun saveLastLan(lanTag: String, endpoint: LanEndpoint) {
        prefs.edit().putString(KEY_LAST_LAN, "$lanTag|${endpoint.host}|${endpoint.port}").apply()
    }

    private companion object {
        const val KEY = "mode"
        const val KEY_LAST_LAN = "last_lan"
    }
}
