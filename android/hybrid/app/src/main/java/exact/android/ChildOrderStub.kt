@file:Suppress("UNUSED_PARAMETER")
package exact.android

internal const val PAINT_ORDER = false
typealias ChildOrder = Any
internal inline var SceneNode.sourceChildren: IntArray?
    get() = null
    set(value) {}
internal inline val SceneNode.readingChildren get() = children
