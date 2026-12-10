package uz.bellissimo.smsbridge

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ClipTextTest {

    @Test
    fun onlyShortNonBlankTextIsShared() {
        assertEquals("123456", ClipText.shareable("123456"))
        assertEquals(" spaced ", ClipText.shareable(" spaced "))
        assertNull(ClipText.shareable(null))
        assertNull(ClipText.shareable(""))
        assertNull(ClipText.shareable(" \n\t"))
        val limit = "a".repeat(ClipText.MAX_CHARS)
        assertEquals(limit, ClipText.shareable(limit))
        assertNull(ClipText.shareable("a".repeat(ClipText.MAX_CHARS + 1)))
    }

    @Test
    fun limitCountsCharactersLikeTheMac() {
        // An emoji is two UTF-16 units but one character, as Rust counts it.
        val emoji = "😀".repeat(ClipText.MAX_CHARS)
        assertEquals(emoji, ClipText.shareable(emoji))
        assertNull(ClipText.shareable(emoji + "a"))
        val cyrillic = "д".repeat(ClipText.MAX_CHARS)
        assertEquals(cyrillic, ClipText.shareable(cyrillic))
    }

    @Test
    fun sendReportsEachOutcome() {
        val sent = mutableListOf<String>()
        val connected: (String) -> Boolean = { sent += it; true }
        assertEquals(ClipOutcome.SENT, ClipBridge.send("482913", connected))
        assertEquals(listOf("482913"), sent)
        assertEquals(ClipOutcome.EMPTY, ClipBridge.send(null, connected))
        assertEquals(ClipOutcome.EMPTY, ClipBridge.send("   ", connected))
        assertEquals(ClipOutcome.TOO_LONG, ClipBridge.send("x".repeat(ClipText.MAX_CHARS + 1), connected))
        assertEquals(listOf("482913"), sent)
        assertEquals(ClipOutcome.OFFLINE, ClipBridge.send("hi", null))
        assertEquals(ClipOutcome.OFFLINE, ClipBridge.send("hi") { false })
    }

    @Test
    fun everyOutcomeHasAMessage() {
        for (outcome in ClipOutcome.values()) {
            assert(ClipBridge.message(outcome).isNotBlank())
        }
    }
}
