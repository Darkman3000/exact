package exact.android

import android.os.Build
import android.view.View
import android.view.Window
import android.view.WindowInsetsController

internal const val STATUS_BAR_STYLE = true

internal open class StatusBarOwner {
    private var preference = 0
    private var lightIcons: Boolean? = null

    // A theme change keeps the request from the last successfully applied scene.
    @Suppress("DEPRECATION")
    fun syncStatusBar(window: Window, dark: Boolean, flags: Int = preference) {
        preference = flags and 1.inv()
        val light = when (preference) {
            0 -> dark
            2 -> true
            4 -> false
            else -> error("Invalid status icon flags $flags")
        }
        if (lightIcons == light) return
        if (Build.VERSION.SDK_INT >= 30) {
            val mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
            val controller = window.insetsController ?: return
            controller.setSystemBarsAppearance(if (light) 0 else mask, mask)
        } else {
            val decor = window.decorView
            val mask = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
            val old = decor.systemUiVisibility
            decor.systemUiVisibility = if (light) old and mask.inv() else old or mask
        }
        lightIcons = light
    }
}
