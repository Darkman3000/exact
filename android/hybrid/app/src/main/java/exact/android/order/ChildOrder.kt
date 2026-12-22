package exact.android

internal const val PAINT_ORDER = true

open class ChildOrder {
    internal var sourceChildren: IntArray? = null
}

internal val SceneNode.readingChildren get() = sourceChildren ?: children
