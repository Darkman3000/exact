@file:Suppress("UNUSED_PARAMETER")
package exact.android

import android.view.Window

internal const val STATUS_BAR_STYLE = false
internal typealias StatusBarOwner = Any

internal fun ExactWindowInsets.syncStatusBar(window: Window, dark: Boolean, flags: Int = 0) {}
