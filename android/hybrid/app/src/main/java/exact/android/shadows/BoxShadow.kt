package exact.android

import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Picture
import org.exact.scene.ShadowWire
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.roundToInt

internal const val BOX_SHADOWS = true

// CSS Backgrounds 3 §6.1.1 preserves square corners and tapers small radii.
private fun spreadRadius(radius: Float, spread: Float): Float {
    if (radius >= spread) return (radius + spread).coerceAtLeast(0f)
    val remaining = 1f - radius / spread
    return radius + spread * (1f - remaining * remaining * remaining)
}

open class ShadowHost : ScrollSnapHost() {
    private class Shadows(val wire: String, val dark: Boolean) {
        val layers = checkNotNull(ShadowWire.decode(wire)) { "Invalid box shadow" }
        val inset = layers.any { it.inset }
        val outset = layers.maxOf {
            if (it.inset) 0f else maxOf(abs(it.offsetX), abs(it.offsetY)) + it.spread.coerceAtLeast(0f) + 2f * it.blur + 1f
        }
    }

    // Use node identity so hot lookups never box a scene ID. Remove entries before pooling.
    private val shadows = HashMap<SceneNode, Shadows>()
    private val overflow = HashMap<SceneNode, Float>()
    private var changed = false
    private val paint by lazy(LazyThreadSafetyMode.NONE) { Paint(Paint.ANTI_ALIAS_FLAG) }
    private val corners = FloatArray(8)

    internal fun clearShadows() {
        shadows.clear()
        overflow.clear()
    }

    internal fun removeShadow(node: SceneNode) {
        if (shadows.remove(node) != null) changed = true
    }

    internal fun updateShadow(node: SceneNode, wire: String?, dark: Boolean): Boolean {
        val old = shadows[node]
        if (old?.wire == wire && (old == null || old.dark == dark)) return false
        val next = wire?.let { Shadows(it, dark) }
        if (next == null) shadows.remove(node) else shadows[node] = next
        if (old?.outset != next?.outset) changed = true
        return true
    }

    internal fun hasShadow(node: SceneNode) = node in shadows
    internal fun shadowOverflow(node: SceneNode) = node in overflow

    internal fun shadowBoundsChanged(node: SceneNode, clipped: Boolean, flags: Int) {
        if (node in overflow || clipped != node.clipEnabled || (flags xor node.flags) and FLAG_SCROLLS != 0) changed = true
    }

    internal fun indexShadows(scene: SceneState, topology: Boolean) {
        if (!topology && !changed) return
        changed = false
        overflow.clear()
        for ((node, entry) in shadows) {
            var margin = entry.outset
            var at = node
            for (depth in 0 until MAX_SCENE_DEPTH) {
                if (margin <= (overflow[at] ?: 0f)) break
                overflow[at] = margin
                val parent = scene.nodes[at.parentId] ?: break
                if (parent.isScrollable || parent.clipEnabled) break
                // Keep a conservative bound through translations and descendants outside the face.
                val x = at.x + scene.transforms.dx(at)
                val y = at.y + scene.transforms.dy(at)
                margin += maxOf(maxOf(-x, -y), maxOf(x + at.width - parent.width, y + at.height - parent.height), 0f)
                at = parent
            }
        }
    }

    internal fun shadowVisible(node: SceneNode, left: Float, top: Float, right: Float, bottom: Float): Boolean {
        val margin = overflow[node] ?: return false
        return maxOf(maxOf(left, right), maxOf(top, bottom)) <= margin
    }

    // A software recording can include distant shadows without allocating a bitmap for the gap.
    private var lift: Picture? = null
    private var liftPad = 0f

    internal fun captureLift(node: SceneNode, w: Int, h: Int, density: Float, draw: (Canvas, SceneNode) -> Unit) {
        val pad = ceil(overflow.getValue(node) * density).toInt().coerceAtMost((Int.MAX_VALUE - maxOf(w, h)) / 2)
        liftPad = pad.toFloat()
        lift = Picture().apply {
            val recording = beginRecording(w + 2 * pad, h + 2 * pad)
            recording.translate(liftPad, liftPad)
            draw(recording, node)
            endRecording()
        }
    }

    internal fun hasLift() = lift != null

    internal fun drawLift(canvas: Canvas) {
        canvas.translate(-liftPad, -liftPad)
        lift?.draw(canvas)
    }

    internal fun clearLift() {
        lift = null
    }

    internal fun drawShadows(
        canvas: Canvas, primitives: CanvasPrimitives, node: SceneNode, density: Float, w: Float, h: Float,
        inset: Boolean, overlay: Boolean, gestures: GestureController,
    ) {
        val entry = shadows[node] ?: return
        if (inset && !entry.inset || !inset && entry.outset == 0f) return
        val box = primitives.tmpRectF
        if (inset) {
            box.set(node.borderLeft * density, node.borderTop * density, w - node.borderRight * density, h - node.borderBottom * density)
            if (box.isEmpty) return
        }
        val path = primitives.roundPath(node, w, h, if (inset) box else null)
        val radii = primitives.tmpRadii
        // The overlay owns the face opacity. Its canvas shadows still need the same sample.
        val opacity = if (overlay) node.opacity * (gestures.transformFor(node.id)?.opacity ?: 1f) else 1f
        if (opacity <= 0f) return
        val saved = if (opacity >= 1f) canvas.save() else canvas.saveLayerAlpha(null, (opacity * 255f).roundToInt())
        if (inset) canvas.clipPath(path) else if (!box.isEmpty) canvas.clipOutPath(path)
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
                    corners[j] = spreadRadius(radii[j], spread)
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
