package uz.bellissimo.smsbridge

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import org.json.JSONObject
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

data class StoredPairing(
    val pid: String,
    val macPublic: ByteArray,
    val token: ByteArray,
    val phoneSecret: ByteArray,
    val relayUrl: String,
    val port: Int,
    val macName: String,
    /** True once the Mac confirmed the pairing with pair_ok. */
    val confirmed: Boolean,
) {
    val sessionKey: ByteArray by lazy { BridgeCrypto.deriveKey(phoneSecret, macPublic, token) }
    val lanTag: String by lazy { BridgeCrypto.lanTag(token) }
}

/**
 * Stores the pairing as one blob encrypted with a non-exportable Android Keystore key.
 * Backups are disabled in the manifest, so the blob never leaves the device.
 */
class SecureStore(context: Context) {
    private val prefs = context.getSharedPreferences("smsbridge", Context.MODE_PRIVATE)

    private fun wrappingKey(): SecretKey {
        val keyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (keyStore.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        generator.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return generator.generateKey()
    }

    fun save(p: StoredPairing) {
        val json = JSONObject()
            .put("pid", p.pid)
            .put("mpk", BridgeCrypto.b64(p.macPublic))
            .put("tok", BridgeCrypto.b64(p.token))
            .put("psk", BridgeCrypto.b64(p.phoneSecret))
            .put("relay", p.relayUrl)
            .put("port", p.port)
            .put("name", p.macName)
            .put("confirmed", p.confirmed)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, wrappingKey()) }
        val blob = cipher.iv + cipher.doFinal(json.toString().toByteArray())
        prefs.edit().putString(KEY_BLOB, BridgeCrypto.b64(blob)).apply()
    }

    fun load(): StoredPairing? {
        val blob = prefs.getString(KEY_BLOB, null)?.let(BridgeCrypto::unb64) ?: return null
        return try {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, wrappingKey(), GCMParameterSpec(128, blob, 0, 12))
            val json = JSONObject(String(cipher.doFinal(blob, 12, blob.size - 12)))
            StoredPairing(
                pid = json.getString("pid"),
                macPublic = BridgeCrypto.unb64(json.getString("mpk")),
                token = BridgeCrypto.unb64(json.getString("tok")),
                phoneSecret = BridgeCrypto.unb64(json.getString("psk")),
                relayUrl = json.optString("relay", ""),
                port = json.optInt("port", 48484),
                macName = json.optString("name", "Mac"),
                confirmed = json.optBoolean("confirmed", false),
            )
        } catch (e: Exception) {
            null // Keystore key lost (e.g. device reset of lock screen): user must pair again.
        }
    }

    fun clear() {
        prefs.edit().remove(KEY_BLOB).apply()
    }

    private companion object {
        const val ALIAS = "smsbridge_pairing_wrap"
        const val KEY_BLOB = "pairing_blob"
    }
}
