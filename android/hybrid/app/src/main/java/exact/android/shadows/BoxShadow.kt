package exact.android

import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import org.exact.scene.ShadowWire
import kotlin.math.abs

internal const val BOX_SHADOWS = true

open class ShadowHost : PlacementOwner() {
    private class Shadows(val wire: String, val dark: Boolean) {
        val layers = checkNotNull(ShadowWire.decode(wire)) { "Invalid box shadow" }
        val outer = layers.any { !it.inset }
        val inset = layers.any { it.inset }
    }

    private val shadows = HashMap<Int, Shadows>()
    private val overflow = HashSet<Int>()
    private var changed = false
    private val paint by lazy(LazyThreadSafetyMode.NONE) { Paint(Paint.ANTI_ALIAS_FLAG) }
    private val corners = FloatArray(8)

    internal fun clearShadows() {
        shadows.clear()
        overflow.clear()
    }

    internal fun updateShadow(id: Int, wire: String?, dark: Boolean): Boolean {
        val old = shadows[id]
        if (old?.wire == wire && (old == null || old.dark == dark)) return false
        val next = wire?.let { Shadows(it, dark) }
        if (next == null) shadows.remove(id) else shadows[id] = next
        if (old?.outer != next?.outer) changed = true
        return true
    }

    internal fun hasShadow(id: Int, inset: Boolean = false): Boolean {
        val entry = shadows[id] ?: return false
        return if (inset) entry.inset else entry.outer
    }

    internal fun shadowOverflow(id: Int) = id in overflow

    internal fun indexShadows(nodes: Map<Int, SceneNode>, parentsChanged: Boolean) {
        if (!parentsChanged && !changed) return
        changed = false
        overflow.clear()
        for ((id, entry) in shadows) {
            if (!entry.outer) continue
            var at = id
            while (at != 0 && overflow.add(at)) at = nodes[at]?.parentId ?: 0
        }
    }

    internal fun paintShadows(
        canvas: Canvas, id: Int, density: Float, inset: Boolean, path: Path, box: RectF, radii: FloatArray,
    ) {
        val entry = shadows.getValue(id)
        val saved = canvas.save()
        if (inset) canvas.clipPath(path) else canvas.clipOutPath(path)
        for (i in entry.layers.indices.reversed()) {
            val layer = entry.layers[i]
            if (layer.inset != inset) continue
            val rgba = if (entry.dark) layer.darkRgba else layer.lightRgba
            if (rgba and 255 == 0) continue
            val color = (rgba ushr 8) or (rgba shl 24)
            val dx = layer.offsetX * density
            val dy = layer.offsetY * density
            val blur = layer.blur * density
            val spread = layer.spread * density * (if (inset) -1 else 1)
            path.rewind()
            if (inset) {
                // Cast from the area outside the hole, far enough to cover the blurred edge.
                val pad = maxOf(abs(dx), abs(dy)) + abs(spread) + blur * 2 + 1
                path.addRect(box.left - pad, box.top - pad, box.right + pad, box.bottom + pad, Path.Direction.CCW)
            }
            if (box.width() + 2 * spread > 0 && box.height() + 2 * spread > 0) {
                for (j in corners.indices) {
                    corners[j] = if (radii[j] == 0f) 0f else (radii[j] + spread).coerceAtLeast(0f)
                }
                path.addRoundRect(box.left - spread, box.top - spread, box.right + spread, box.bottom + spread, corners, Path.Direction.CW)
            }
            if (blur > 0f) {
                // Android maps radius r to sigma r / sqrt(3) + 0.5. CSS uses half the blur length.
                paint.color = Color.TRANSPARENT
                paint.setShadowLayer(((blur - 1f) * 0.8660254f).coerceAtLeast(0.01f), dx, dy, color)
            } else {
                paint.clearShadowLayer()
                paint.color = color
                path.offset(dx, dy)
            }
            canvas.drawPath(path, paint)
        }
        canvas.restoreToCount(saved)
    }
}
