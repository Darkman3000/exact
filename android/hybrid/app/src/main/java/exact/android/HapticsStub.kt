@file:Suppress("UNUSED_PARAMETER")
package exact.android

import android.view.View

internal const val HAPTIC_COMMANDS = false
internal inline fun ExactActivity.drainHaptics(handle: Long, target: () -> View?) {}
