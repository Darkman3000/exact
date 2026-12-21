package exact.android

internal const val GUARDED_PRESSES = false

@Suppress("UNUSED_PARAMETER")
internal class WindowPress(id: android.view.WindowId, tree: android.view.ViewTreeObserver, focused: Boolean) {
    fun begin(time: Long) {}
    fun canRelease() = true
    fun cancel() {}
    fun release(
        view: ExactCanvasView, scene: SceneState, x: Float, y: Float,
        rev: Long, id: Int, generation: Int, onPress: (Long, Int, Int) -> Unit,
    ) {}
    fun close() {}
}
