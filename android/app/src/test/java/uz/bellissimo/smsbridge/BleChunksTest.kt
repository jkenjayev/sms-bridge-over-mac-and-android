package uz.bellissimo.smsbridge

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test

class BleChunksTest {
    private fun roundtrip(frame: ByteArray, max: Int): ByteArray? {
        val r = BleChunks.Reassembler()
        var out: ByteArray? = null
        for (chunk in BleChunks.split(frame, max)) {
            assert(chunk.size <= max)
            out = r.push(chunk)
        }
        return out
    }

    @Test fun smallAndLargeFramesRoundtrip() {
        assertArrayEquals(byteArrayOf(1), roundtrip(byteArrayOf(1), 20))
        val big = ByteArray(Frames.MAX_FRAME_LEN) { (it % 251).toByte() }
        assertArrayEquals(big, roundtrip(big, BleChunks.MIN_PAYLOAD))
        assertArrayEquals(big, roundtrip(big, 512))
        assertArrayEquals(ByteArray(0), roundtrip(ByteArray(0), 20))
    }

    @Test fun exactMultipleOfBodySize() {
        val frame = ByteArray(19 * 3) { 7 }
        assertEquals(3, BleChunks.split(frame, 20).size)
        assertArrayEquals(frame, roundtrip(frame, 20))
    }

    @Test fun splitMatchesRustFormat() {
        val chunks = BleChunks.split(byteArrayOf(1, 2, 3, 4, 5), 3)
        assertEquals(listOf(listOf<Byte>(1, 1, 2), listOf<Byte>(0, 3, 4), listOf<Byte>(2, 5)), chunks.map { it.toList() })
    }

    @Test fun badInputIsRejected() {
        assertThrows(IllegalArgumentException::class.java) { BleChunks.split(byteArrayOf(1), 1) }
        assertThrows(IllegalArgumentException::class.java) { BleChunks.split(ByteArray(Frames.MAX_FRAME_LEN + 1), 20) }
    }

    @Test fun chunkWithoutStartOrWithBadFlagsIsDropped() {
        val r = BleChunks.Reassembler()
        assertNull(r.push(byteArrayOf(0, 1, 2)))
        assertNull(r.push(ByteArray(0)))
        assertNull(r.push(byteArrayOf(4, 1)))
    }

    @Test fun newStartDiscardsPartialFrame() {
        val r = BleChunks.Reassembler()
        assertNull(r.push(byteArrayOf(1, 1, 1)))
        assertArrayEquals(byteArrayOf(9), r.push(byteArrayOf(3, 9)))
    }

    @Test fun oversizeFrameIsDropped() {
        val r = BleChunks.Reassembler()
        assertNull(r.push(byteArrayOf(1) + ByteArray(Frames.MAX_FRAME_LEN)))
        assertNull(r.push(byteArrayOf(0, 1)))
        assertNull(r.push(byteArrayOf(2, 1)))
    }
}
