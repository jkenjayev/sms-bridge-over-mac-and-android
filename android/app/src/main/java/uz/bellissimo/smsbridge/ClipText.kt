package uz.bellissimo.smsbridge

/**
 * Shared clipboard rules. Mirror of crates/bridge-core/src/clip.rs: only short, non-blank text
 * is shared, and the limit counts characters (code points), as Rust does. Clipboard text is
 * never logged.
 */
object ClipText {
    const val MAX_CHARS = 100

    /** The text to share, or null when it stays on this device: empty, only whitespace, or too long. */
    fun shareable(text: CharSequence?): String? {
        val s = text?.toString() ?: return null
        if (s.isBlank() || s.codePointCount(0, s.length) > MAX_CHARS) return null
        return s
    }
}

enum class ClipOutcome { SENT, EMPTY, TOO_LONG, OFFLINE }

/**
 * Hands text from the Quick Settings tile or the Share menu to the running [BridgeService].
 * The service sets [sender] while it runs; it returns false when the Mac is not connected.
 */
object ClipBridge {
    @Volatile var sender: ((String) -> Boolean)? = null

    fun send(text: CharSequence?): ClipOutcome = send(text, sender)

    fun send(text: CharSequence?, sender: ((String) -> Boolean)?): ClipOutcome {
        if (text.isNullOrBlank()) return ClipOutcome.EMPTY
        val shareable = ClipText.shareable(text) ?: return ClipOutcome.TOO_LONG
        val send = sender ?: return ClipOutcome.OFFLINE
        return if (send(shareable)) ClipOutcome.SENT else ClipOutcome.OFFLINE
    }

    fun message(outcome: ClipOutcome): String = when (outcome) {
        ClipOutcome.SENT -> "Sent to Mac"
        ClipOutcome.EMPTY -> "No text to send"
        ClipOutcome.TOO_LONG -> "Too long to send. Up to ${ClipText.MAX_CHARS} characters."
        ClipOutcome.OFFLINE -> "Mac not connected. Open SMS Bridge and try again."
    }
}
