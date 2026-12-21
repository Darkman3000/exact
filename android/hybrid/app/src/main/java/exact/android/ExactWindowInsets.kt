package exact.android

import android.app.Activity
import android.graphics.Color
import android.graphics.Insets
import android.os.Build
import android.view.View
import android.view.ViewTreeObserver
import android.view.Window
import android.view.WindowInsets
import android.view.WindowInsetsController
import kotlin.math.roundToInt

internal data class WindowSample(
    val width: Float, val height: Float, val font: WindowFont, val top: Float, val right: Float,
    val bottom: Float, val left: Float, val keyboard: Float,
)

/** UI-thread window measurements. Only immutable samples cross to the session owner. */
internal class ExactWindowInsets(
    private val activity: Activity,
    val density: Float,
    private val onResize: (WindowSample) -> Unit,
) {
    private var pending = false
    private val safeTypes: Int
        get() = WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout()

    var current: WindowSample = initialSample()
        private set
    var padded: WindowSample? = null
        private set

    private fun initialSample(): WindowSample {
        if (Build.VERSION.SDK_INT >= 30) {
            val metrics = activity.windowManager.currentWindowMetrics
            val bounds = metrics.bounds
            return sample(bounds.width(), bounds.height(), metrics.windowInsets)
        }
        val dm = activity.resources.displayMetrics
        return sample(dm.widthPixels, dm.heightPixels, null)
    }

    fun attach(root: View) {
        root.setOnApplyWindowInsetsListener { view, insets ->
            resample(view)
            insets
        }
        root.addOnLayoutChangeListener { view, _, _, _, _, _, _, _, _ -> resample(view) }
    }

    // Bounds and IME changes arrive in either order during a resize. Read both
    // after layout so the owner never combines two different traversals.
    fun resample(root: View) {
        if (pending) return
        pending = true
        root.viewTreeObserver.addOnPreDrawListener(object : ViewTreeObserver.OnPreDrawListener {
            override fun onPreDraw(): Boolean {
                root.viewTreeObserver.removeOnPreDrawListener(this)
                pending = false
                val insets = root.rootWindowInsets ?: return true
                if (root.width <= 0 || root.height <= 0) return true
                val next = sample(root.width, root.height, insets, current)
                if (next != current) {
                    current = next
                    onResize(next)
                }
                return true
            }
        })
    }

    @Suppress("DEPRECATION")
    private fun sample(width: Int, height: Int, insets: WindowInsets?, previous: WindowSample? = null): WindowSample {
        val safe = when {
            insets == null -> Insets.NONE
            Build.VERSION.SDK_INT >= 30 -> if (previous == null) insets.getInsetsIgnoringVisibility(safeTypes)
                else insets.getInsets(safeTypes)
            // API 29 includes the keyboard in system window insets.
            else -> {
                val cutout = insets.displayCutout
                Insets.of(
                    maxOf(insets.systemWindowInsetLeft, cutout?.safeInsetLeft ?: 0),
                    maxOf(insets.systemWindowInsetTop, cutout?.safeInsetTop ?: 0),
                    maxOf(insets.systemWindowInsetRight, cutout?.safeInsetRight ?: 0),
                    maxOf(insets.systemWindowInsetBottom, cutout?.safeInsetBottom ?: 0),
                )
            }
        }
        val keyboard = if (Build.VERSION.SDK_INT >= 30 && insets != null) insets.getInsets(WindowInsets.Type.ime()).bottom else 0
        return WindowSample(
            width / density, height / density, windowFont(activity.resources.displayMetrics, previous),
            safe.top / density, safe.right / density, safe.bottom / density, safe.left / density, keyboard / density,
        )
    }

    fun pad(root: View, sample: WindowSample, background: Int) {
        val d = activity.resources.displayMetrics.density
        padded = sample
        root.setBackgroundColor(background)
        root.setPadding(
            (sample.left * d).roundToInt(),
            (sample.top * d).roundToInt(),
            (sample.right * d).roundToInt(),
            (sample.bottom * d).roundToInt(),
        )
    }

    fun unpad(root: View) {
        padded = null
        root.background = null
        root.setPadding(0, 0, 0, 0)
    }
}

@Suppress("DEPRECATION")
internal fun Window.applyEdgeToEdge(background: Int) {
    if (Build.VERSION.SDK_INT >= 30) setDecorFitsSystemWindows(false)
    if (Build.VERSION.SDK_INT < 35) {
        statusBarColor = Color.TRANSPARENT
        navigationBarColor = Color.TRANSPARENT
    }
    if (Build.VERSION.SDK_INT >= 29) isNavigationBarContrastEnforced = false
    decorView.setBackgroundColor(background)
}

@Suppress("DEPRECATION")
internal fun Window.applySystemBarAppearance(dark: Boolean) {
    if (Build.VERSION.SDK_INT >= 30) {
        val mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
            WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
        insetsController?.setSystemBarsAppearance(if (dark) 0 else mask, mask)
    } else {
        val decor = decorView
        val mask = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
        val flags = decor.systemUiVisibility
        decor.systemUiVisibility = if (dark) flags and mask.inv() else flags or mask
    }
}
