package uz.bellissimo.smsbridge

/** Where a phone call is in its life, as sent to the Mac. */
enum class CallPhase(val wire: String) { RINGING("ringing"), ACTIVE("active"), ENDED("ended"), MISSED("missed") }

data class CallUpdate(val callId: String, val phase: CallPhase, val incoming: Boolean, val address: String?)

/**
 * Turns the system's phone-state broadcasts (RINGING, OFFHOOK, IDLE) into one update per change.
 * Pure logic with no Android classes, so it can be unit-tested. The number often arrives in a
 * second RINGING broadcast, so a ringing call is re-reported once when its number becomes known.
 */
class CallTracker(private val newId: () -> String) {
    private data class Current(val id: String, val incoming: Boolean, var answered: Boolean, var address: String?)

    private var current: Current? = null
    private var expectedDial: String? = null

    val isRinging: Boolean get() = current?.let { it.incoming && !it.answered } == true
    val isLive: Boolean get() = current != null

    /** The Mac asked to dial this number; the next outgoing call is shown with it. */
    fun expectOutgoing(address: String) { expectedDial = address }

    fun onPhoneState(state: String?, number: String?): CallUpdate? {
        val clean = number?.takeIf { it.isNotBlank() }
        val cur = current
        return when (state) {
            "RINGING" -> when {
                cur == null -> Current(newId(), true, false, clean).also { current = it }.update(CallPhase.RINGING)
                cur.incoming && !cur.answered && cur.address == null && clean != null -> {
                    cur.address = clean
                    cur.update(CallPhase.RINGING)
                }
                else -> null
            }
            "OFFHOOK" -> when {
                cur == null -> {
                    val c = Current(newId(), false, true, expectedDial ?: clean)
                    expectedDial = null
                    current = c
                    c.update(CallPhase.ACTIVE)
                }
                !cur.answered -> {
                    cur.answered = true
                    cur.update(CallPhase.ACTIVE)
                }
                else -> null
            }
            "IDLE" -> {
                current = null
                expectedDial = null
                cur?.update(if (cur.incoming && !cur.answered) CallPhase.MISSED else CallPhase.ENDED)
            }
            else -> null
        }
    }

    private fun Current.update(phase: CallPhase) = CallUpdate(id, phase, incoming, address)
}
