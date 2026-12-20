@file:Suppress("UNUSED_PARAMETER")
package exact.android

import android.graphics.Canvas

internal const val BOX_SHADOWS = false
typealias ShadowHost = ScrollSnapHost

internal fun SceneState.clearShadows() {}
internal fun SceneState.removeShadow(node: SceneNode) {}
internal fun SceneState.updateShadow(node: SceneNode, wire: String?, dark: Boolean) = false
internal fun SceneState.shadowBoundsChanged(node: SceneNode, clipped: Boolean, flags: Int) {}
internal fun SceneState.indexShadows(scene: SceneState, topology: Boolean) {}
internal fun SceneState.hasShadow(node: SceneNode) = false
internal fun SceneState.shadowOverflow(node: SceneNode) = false
internal fun SceneState.shadowVisible(
    node: SceneNode, left: Float, top: Float, right: Float, bottom: Float,
) = false
internal fun SceneState.drawShadows(
    canvas: Canvas, primitives: CanvasPrimitives, node: SceneNode, density: Float, w: Float, h: Float,
    inset: Boolean, overlay: Boolean, gestures: GestureController,
) {}
internal fun SceneState.captureLift(node: SceneNode, w: Int, h: Int, density: Float, draw: (Canvas, SceneNode) -> Unit) {}
internal fun SceneState.hasLift() = false
internal fun SceneState.drawLift(canvas: Canvas) {}
internal fun SceneState.clearLift() {}
