package exact.android

import android.os.Build
import android.view.View
import android.view.Window
import android.view.WindowInsetsController

internal const val STATUS_BAR_STYLE = true

@Suppress("DEPRECATION")
internal fun legacyStatusFlags(old: Int, light: Boolean, preference: Int, cover: Boolean): Int {
    val layout = View.SYSTEM_UI_FLAG_LAYOUT_STABLE or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
    val mask = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
    val flags = if (cover && preference != 0) old or layout else old and layout.inv()
    return if (light) flags and mask.inv() else flags or mask
}

internal fun statusPreference(flags: Int, incoming: Boolean): Int =
    (if (incoming) flags ushr 2 else flags) and 6

internal fun PredictiveBackController.exposesStatusBar(
    scene: SceneState,
    frame: ExactPredictiveBack.StackFrame?,
    outY: Float,
    inset: Float,
    density: Float,
): Boolean {
    val iconY = inset * 0.5f
    if (frame == null || inset <= 0f || outY >= iconY) return false
    // The renderer scales about the pivot, then translates the outgoing card.
    val top = outY + frame.pivotYPx * (1f - frame.outgoingScale) + frame.outgoingTyPx
    if (top < iconY) return false
    return anyIncomingMatches { id ->
        val origin = ExactPredictiveBack.absOriginPx(scene, id, density)
        ExactPredictiveBack.unpackOriginY(origin) <= 0f
    }
}

internal open class StatusBarOwner {
    private var preferences = 0
    private var preview = false
    private var cover = false
    private var lightIcons: Boolean? = null

    // A theme change keeps the request from the last successfully applied scene.
    // Return true when decor takes ownership of the top inset again on API 29.
    @Suppress("DEPRECATION")
    fun syncStatusBar(
        window: Window,
        dark: Boolean,
        flags: Int = preferences,
        drawsToEdge: Boolean = cover,
        incoming: Boolean = preview,
    ): Boolean {
        cover = drawsToEdge
        preferences = flags
        preview = incoming
        val preference = statusPreference(flags, incoming)
        val light = when (preference) {
            0 -> dark
            2 -> true
            4 -> false
            else -> error("Invalid status icon flags $flags")
        }
        if (Build.VERSION.SDK_INT >= 30) {
            if (lightIcons == light) return false
            val mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
            val controller = window.insetsController ?: return false
            controller.setSystemBarsAppearance(if (light) 0 else mask, mask)
            lightIcons = light
            return false
        }
        val decor = window.decorView
        val old = decor.systemUiVisibility
        val next = legacyStatusFlags(old, light, preference, cover)
        if (old != next) decor.systemUiVisibility = next
        return (old and next.inv()) and View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN != 0
    }
}
