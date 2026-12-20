@file:Suppress("UNUSED_PARAMETER")
package exact.android

import android.view.Window

internal const val STATUS_BAR_STYLE = false
typealias StatusBarOwner = ScrollSnapHost

internal fun SceneState.readStatus(handle: Long, sample: WindowSample) {}
internal fun SceneState.bindStatus(window: Window, dark: Boolean) {}
internal fun SceneState.applyStatus() {}
internal fun SceneState.holdStatus(active: Boolean) {}
internal fun SceneState.themeChanged(dark: Boolean) {}
