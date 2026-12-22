package exact.android

import android.os.Build
import android.view.HapticFeedbackConstants as Feedback
import android.view.View

internal const val HAPTIC_COMMANDS = true

internal object HapticNative {
    @JvmStatic external fun take(handle: Long): ByteArray?
}

// Action indices follow exact_plan::HAPTIC_KINDS. Gestures have their own codes.
internal fun hapticFeedback(kind: Byte, sdk: Int): Int = when (kind.toInt()) {
    0 -> Feedback.CLOCK_TICK
    1, 3, 6 -> Feedback.CONTEXT_CLICK
    2, 5 -> Feedback.KEYBOARD_TAP
    4 -> Feedback.LONG_PRESS
    7 -> if (sdk >= 30) Feedback.CONFIRM else Feedback.VIRTUAL_KEY
    8, 9 -> if (sdk >= 30) Feedback.REJECT else Feedback.LONG_PRESS
    else -> error("Unknown action haptic $kind")
}

internal inline fun ExactActivity.drainHaptics(handle: Long, crossinline target: () -> View?) {
    val kinds = HapticNative.take(handle) ?: return
    postOwnerResult {
        if (isDestroyed || isFinishing) return@postOwnerResult
        val view = target() ?: return@postOwnerResult
        for (kind in kinds) view.performHapticFeedback(hapticFeedback(kind, Build.VERSION.SDK_INT))
    }
}
