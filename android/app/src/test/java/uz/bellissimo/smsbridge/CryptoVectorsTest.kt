package uz.bellissimo.smsbridge

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

/**
 * Pins the Kotlin crypto to the bytes produced by crates/bridge-core (Rust) and checked
 * independently with Python `cryptography`. If this fails, phone and Mac can't talk.
 */
class CryptoVectorsTest {
    private fun hex(s: String) = s.chunked(2).map { it.toInt(16).toByte() }.toByteArray()
    private val macSecret = ByteArray(32) { 0x11 }
    private val phoneSecret = ByteArray(32) { 0x22 }
    private val token = ByteArray(32) { 0x33 }
    private val nonce = ByteArray(12) { 0x44 }

    @Test fun publicKeysMatchRust() {
        assertArrayEquals(hex("7b4e909bbe7ffe44c465a220037d608ee35897d31ef972f07f74892cb0f73f13"), BridgeCrypto.publicFromSecret(macSecret))
        assertArrayEquals(hex("0faa684ed28867b97f4a6a2dee5df8ce974e76b7018e3f22a1c4cf2678570f20"), BridgeCrypto.publicFromSecret(phoneSecret))
    }

    @Test fun sealedFrameMatchesRust() {
        val key = BridgeCrypto.deriveKey(phoneSecret, BridgeCrypto.publicFromSecret(macSecret), token)
        val sealed = BridgeCrypto.sealWithNonce(key, nonce, "{\"type\":\"ping\"}".toByteArray(), BridgeCrypto.aad("test-pair"))
        assertArrayEquals(hex("44444444444444444444444406b3e4ded1005570dd47c6d8140e9e4b4968eaa807356dd03319e857eff0ba"), sealed)
        assertEquals("{\"type\":\"ping\"}", String(BridgeCrypto.open(key, sealed, BridgeCrypto.aad("test-pair"))))
        assertThrows(Exception::class.java) { BridgeCrypto.open(key, sealed, BridgeCrypto.aad("other")) }
    }

    @Test fun proofAndLanTagMatchRust() {
        val phonePublic = BridgeCrypto.publicFromSecret(phoneSecret)
        assertArrayEquals(hex("a8dba23a59315a56169c2b651b48a146cbfa7440b91013b5a048e09515de30ea"), BridgeCrypto.pairingProof(token, phonePublic))
        assertEquals("l7TKcD-6jkYi3dKb", BridgeCrypto.lanTag(token))
    }

    @Test fun bleTagMatchesRust() {
        assertArrayEquals(hex("cd023b6aebcc030a0c19dd3d"), BridgeCrypto.bleTag(token))
    }
}
