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

    private companion object {
        const val KEY = "mode"
    }
}
