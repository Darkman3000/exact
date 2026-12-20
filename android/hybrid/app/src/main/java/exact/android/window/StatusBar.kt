package exact.android

import android.os.Build
import android.view.Window
import android.view.WindowInsetsController

internal const val STATUS_BAR_STYLE = true

internal object StatusBarNative {
    @JvmStatic external fun icons(handle: Long, width: Float, top: Float): Int
}

open class StatusBarOwner : ScrollSnapHost() {
    // Only one publication can be in flight. The result queue hands this slot to the UI
    // until it acknowledges or refuses the scene (LLP 1247.000).
    private var inFlight = -1
    private var icons: StatusIcons? = null

    internal fun readStatus(handle: Long, sample: WindowSample) {
        if (Build.VERSION.SDK_INT >= 30) {
            inFlight = StatusBarNative.icons(handle, sample.width, sample.top)
        }
    }

    internal fun bindStatus(window: Window, dark: Boolean) {
        if (Build.VERSION.SDK_INT >= 30) {
            icons = StatusIcons(dark) { light ->
                val mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                window.insetsController?.setSystemBarsAppearance(if (light) 0 else mask, mask)
            }
        }
    }

    internal fun applyStatus() = icons?.apply(inFlight)
    internal fun holdStatus(active: Boolean) = icons?.hold(active)
    internal fun themeChanged(dark: Boolean) = icons?.themeChanged(dark)
}

internal class StatusIcons(private var dark: Boolean, private val write: (Boolean) -> Unit) {
    private var held = false
    private var requested = -1
    // On API 30 the theme write can precede attachment. Publish the first scene explicitly.
    private var light: Boolean? = null

    fun hold(active: Boolean) {
        if (held == active) return
        held = active
        if (!held) apply(requested)
    }

    fun apply(style: Int) {
        requested = style
        if (held) return
        val next = when (style) {
            -1 -> dark
            0 -> false
            1 -> true
            else -> error("Invalid status icon preference $style")
        }
        if (light != next) {
            light = next
            write(next)
        }
    }

    // The window has just reset both bars to the theme.
    fun themeChanged(nextDark: Boolean) {
        dark = nextDark
        val current = light ?: return
        if (!held && requested == -1) light = dark
        else if (current != dark) write(current)
    }
}
