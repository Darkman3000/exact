@file:Suppress("UNUSED_PARAMETER")
package exact.android

import android.graphics.Canvas
import android.graphics.Path
import android.graphics.RectF

internal const val BOX_SHADOWS = false
typealias ShadowHost = PlacementOwner

internal fun SceneState.clearShadows() {}
internal fun SceneState.updateShadow(id: Int, wire: String?, dark: Boolean) = false
internal fun SceneState.indexShadows(nodes: Map<Int, SceneNode>, parentsChanged: Boolean) {}
internal fun SceneState.hasShadow(id: Int, inset: Boolean = false) = false
internal fun SceneState.shadowOverflow(id: Int) = false
internal fun SceneState.paintShadows(
    canvas: Canvas, id: Int, density: Float, inset: Boolean, path: Path, box: RectF, radii: FloatArray,
) {}
