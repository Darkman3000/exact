package android.view

class View {
    val played = mutableListOf<Int>()
    fun performHapticFeedback(constant: Int) = played.add(constant)
}
