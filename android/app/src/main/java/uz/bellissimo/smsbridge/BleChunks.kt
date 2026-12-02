package uz.bellissimo.smsbridge

/**
 * Bluetooth LE carries small packets, a frame can be up to [Frames.MAX_FRAME_LEN].
 * Same format as crates/bridge-core/src/link.rs: one header byte (bit0 = start, bit1 = end)
 * followed by up to maxChunk-1 bytes of the frame. GATT keeps order, so there are no sequence numbers.
 */
object BleChunks {
    const val MIN_PAYLOAD = 20
    private const val START = 1
    private const val END = 2

    fun split(frame: ByteArray, maxChunk: Int): List<ByteArray> {
        require(maxChunk >= 2) { "chunk size must be at least 2 bytes" }
        require(frame.size <= Frames.MAX_FRAME_LEN) { "frame too large" }
        if (frame.isEmpty()) return listOf(byteArrayOf((START or END).toByte()))
        val body = maxChunk - 1
        val count = (frame.size + body - 1) / body
        return List(count) { i ->
            var flags = 0
            if (i == 0) flags = flags or START
            if (i == count - 1) flags = flags or END
            byteArrayOf(flags.toByte()) + frame.copyOfRange(i * body, minOf(frame.size, (i + 1) * body))
        }
    }

    /** Puts chunks back together. A bad chunk drops the partial frame; the next start begins afresh. */
    class Reassembler {
        private var buf: java.io.ByteArrayOutputStream? = null

        /** Returns the finished frame, or null while more chunks are needed or the chunk was invalid. */
        @Synchronized fun push(chunk: ByteArray): ByteArray? {
            if (chunk.isEmpty()) return null
            val flags = chunk[0].toInt() and 0xFF
            if (flags and (START or END).inv() != 0) { buf = null; return null }
            if (flags and START != 0) buf = java.io.ByteArrayOutputStream()
            val out = buf ?: return null
            if (out.size() + chunk.size - 1 > Frames.MAX_FRAME_LEN) { buf = null; return null }
            out.write(chunk, 1, chunk.size - 1)
            if (flags and END == 0) return null
            buf = null
            return out.toByteArray()
        }
    }
}
