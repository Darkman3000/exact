// Generated from scene/tables/shadows.json (LLP 1258.003 D2). Do not edit directly.
package org.exact.scene

import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Base64

data class ShadowLayer(
    val inset: Boolean,
    val offsetX: Float,
    val offsetY: Float,
    val blur: Float,
    val spread: Float,
    val lightRgba: Int,
    val darkRgba: Int,
)

object ShadowWire {
    private val MAGIC = byteArrayOf(69.toByte(), 88.toByte(), 83.toByte(), 72.toByte())
    private const val VERSION: Int = 1
    private const val MAX_LAYERS: Int = 8
    private const val FLAG_INSET: Int = 1
    private const val HEADER_BYTES: Int = 6
    private const val LAYER_BYTES: Int = 25

    fun decode(wire: String): List<ShadowLayer>? {
        val bytes = try {
            Base64.getDecoder().decode(wire)
        } catch (_: IllegalArgumentException) {
            return null
        }
        return decodeBytes(bytes)
    }

    fun decodeBytes(bytes: ByteArray): List<ShadowLayer>? {
        if (bytes.size < HEADER_BYTES) return null
        if (bytes[0] != MAGIC[0] || bytes[1] != MAGIC[1] || bytes[2] != MAGIC[2] || bytes[3] != MAGIC[3]) return null
        if ((bytes[4].toInt() and 0xff) != VERSION) return null
        val count = bytes[5].toInt() and 0xff
        if (count !in 1..MAX_LAYERS) return null
        if (bytes.size != HEADER_BYTES + count * LAYER_BYTES) return null
        val buf = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
        val out = ArrayList<ShadowLayer>(count)
        var off = HEADER_BYTES
        repeat(count) {
            val flags = bytes[off].toInt() and 0xff
            if ((flags and FLAG_INSET.inv()) != 0) return null
            val offsetX = buf.getFloat(off + 1)
            val offsetY = buf.getFloat(off + 5)
            val blur = buf.getFloat(off + 9)
            val spread = buf.getFloat(off + 13)
            val lightRgba = buf.getInt(off + 17)
            val darkRgba = buf.getInt(off + 21)
            if (!offsetX.isFinite() || !offsetY.isFinite() || !blur.isFinite() || !spread.isFinite() || blur < 0f) {
                return null
            }
            out.add(ShadowLayer(
                inset = (flags and FLAG_INSET) != 0,
                offsetX = offsetX,
                offsetY = offsetY,
                blur = blur,
                spread = spread,
                lightRgba = lightRgba,
                darkRgba = darkRgba,
            ))
            off += LAYER_BYTES
        }
        return out
    }
}
