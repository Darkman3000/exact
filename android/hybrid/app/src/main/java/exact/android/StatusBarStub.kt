@file:Suppress("UNUSED_PARAMETER")
package exact.android

import android.view.Window

internal const val STATUS_BAR_STYLE = false
internal typealias StatusBarOwner = Any

internal fun ExactWindowInsets.syncStatusBar(
    window: Window,
    dark: Boolean,
    flags: Int = 0,
    drawsToEdge: Boolean = false,
    incoming: Boolean = false,
): Boolean = false

internal fun PredictiveBackController.exposesStatusBar(
    scene: SceneState,
    frame: ExactPredictiveBack.StackFrame?,
    outY: Float,
    inset: Float,
    density: Float,
): Boolean = false
