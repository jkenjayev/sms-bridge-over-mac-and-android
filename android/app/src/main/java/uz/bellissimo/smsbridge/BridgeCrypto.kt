package uz.bellissimo.smsbridge

import com.google.crypto.tink.subtle.X25519
import java.security.GeneralSecurityException
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.Mac
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/**
 * Mirror of crates/bridge-core/src/crypto.rs. Any change here must keep
 * CryptoVectorsTest passing, which pins the exact bytes the Rust side produces.
 */
object BridgeCrypto {
    private const val HKDF_INFO = "smsbridge v1 session key"
    private const val NONCE_LEN = 12
    private const val TAG_BITS = 128
    private val random = SecureRandom()

    fun generateSecret(): ByteArray = X25519.generatePrivateKey()

    fun publicFromSecret(secret: ByteArray): ByteArray = X25519.publicFromPrivate(secret)

    fun deriveKey(mySecret: ByteArray, peerPublic: ByteArray, pairingToken: ByteArray): ByteArray {
        val shared = X25519.computeSharedSecret(mySecret, peerPublic)
        if (shared.all { it == 0.toByte() }) throw GeneralSecurityException("weak shared secret")
        return hkdfSha256(shared, pairingToken, HKDF_INFO.toByteArray(), 32)
    }

    fun aad(pairId: String): ByteArray = "smsbridge-v1|$pairId".toByteArray()

    fun pairingProof(pairingToken: ByteArray, phonePublic: ByteArray): ByteArray = hmac(pairingToken, phonePublic)

    fun lanTag(pairingToken: ByteArray): String =
        b64(hmac(pairingToken, "smsbridge lan tag".toByteArray()).copyOf(12))

    /** 12-byte tag read over Bluetooth LE so the Mac connects only to its own phone (matches Rust `ble_tag`). */
    fun bleTag(pairingToken: ByteArray): ByteArray =
        hmac(pairingToken, "smsbridge ble tag".toByteArray()).copyOf(12)

    fun seal(key: ByteArray, plaintext: ByteArray, aad: ByteArray): ByteArray =
        sealWithNonce(key, ByteArray(NONCE_LEN).also(random::nextBytes), plaintext, aad)

    /** Fixed-nonce variant for test vectors only. */
    internal fun sealWithNonce(key: ByteArray, nonce: ByteArray, plaintext: ByteArray, aad: ByteArray): ByteArray {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, SecretKeySpec(key, "AES"), GCMParameterSpec(TAG_BITS, nonce))
        cipher.updateAAD(aad)
        return nonce + cipher.doFinal(plaintext)
    }

    fun open(key: ByteArray, sealed: ByteArray, aad: ByteArray): ByteArray {
        if (sealed.size < NONCE_LEN + TAG_BITS / 8) throw GeneralSecurityException("sealed payload too short")
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(
            Cipher.DECRYPT_MODE,
            SecretKeySpec(key, "AES"),
            GCMParameterSpec(TAG_BITS, sealed, 0, NONCE_LEN),
        )
        cipher.updateAAD(aad)
        return cipher.doFinal(sealed, NONCE_LEN, sealed.size - NONCE_LEN)
    }

    /** RFC 5869 HKDF with HMAC-SHA256. */
    internal fun hkdfSha256(ikm: ByteArray, salt: ByteArray, info: ByteArray, length: Int): ByteArray {
        val prk = hmac(salt, ikm)
        val out = java.io.ByteArrayOutputStream()
        var previous = ByteArray(0)
        var counter = 1
        while (out.size() < length) {
            previous = hmac(prk, previous + info + byteArrayOf(counter.toByte()))
            out.write(previous)
            counter++
        }
        return out.toByteArray().copyOf(length)
    }

    private fun hmac(key: ByteArray, data: ByteArray): ByteArray =
        Mac.getInstance("HmacSHA256").run {
            init(SecretKeySpec(key, "HmacSHA256"))
            doFinal(data)
        }

    fun constantTimeEquals(a: ByteArray, b: ByteArray): Boolean = MessageDigest.isEqual(a, b)

    fun randomBytes(n: Int): ByteArray = ByteArray(n).also(random::nextBytes)

    fun b64(bytes: ByteArray): String = Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)

    fun unb64(text: String): ByteArray = Base64.getUrlDecoder().decode(text)
}
