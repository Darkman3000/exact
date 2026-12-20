package exact.android

import java.nio.ByteBuffer
import kotlin.math.abs

internal const val LIST_PLACEMENT = true
private const val PLACEMENT_MAGIC = 0x324c5845 // EXL2

// Without list placement the scene inherits the selected scroll snap base directly.
open class PlacementOwner : ScrollSnapHost() {
    internal val placements = ListPlacement()
}

internal fun SceneState.shownScrollY(node: SceneNode) = placements.shownScrollY(this, node)

internal object PlacementNative {
    @JvmStatic external fun scale(h: Long, density: Float)
    @JvmStatic external fun answer(
        h: Long, revision: Long, node: Int, generation: Int,
        sequence: Int, epoch: Int, run: Int, applied: Float, offset: Float, cancelled: Boolean,
    )
    @JvmStatic external fun scroll(
        h: Long, revision: Long, node: Int, generation: Int,
        offset: Float, maximum: Float, live: Boolean, completed: Boolean, now: Long,
    )
}

/** Capture the shown target before posting to the owner. A pooled SceneNode can already
 * represent a different mount when the owner takes the message. */
internal data class ListReport(
    val revision: Long, val id: Int, val generation: Int, val offset: Float, val maximum: Float,
    val live: Boolean = false, val completed: Boolean = false,
    val sequence: Int? = null, val epoch: Int = 0, val run: Int = 0,
    val applied: Float = 0f, val cancelled: Boolean = false,
) {
    fun send(h: Long, now: Long) {
        if (sequence == null) {
            PlacementNative.scroll(h, revision, id, generation, offset, maximum, live, completed, now)
        } else {
            PlacementNative.answer(h, revision, id, generation, sequence, epoch, run, applied, offset, cancelled)
        }
    }
}

internal class ListPlacement {
    private data class Request(
        val sequence: Int, val epoch: Int, val kind: Int, val run: Int, val total: Float, val uniform: Float,
    ) {
        val end get() = kind == 0
        val proven get() = kind == 2 || kind == 4
    }

    private object RestOnCommit

    private class Mount(val generation: Int) {
        var offset = 0f
        var top: Float? = null
        var latest = 0
        var epoch = 0
        var gesture: Any? = null
        var scrolled = false
        var run = 0
        var departedRun = 0
        var applied = 0f
        var uniform = 0f
        var origin = 0f
        var departedEpoch: Int? = null
        var request: Request? = null
        var maximum: Float? = null
        var liveReport: ListReport? = null

        fun remainder(row: Request): Double {
            val departed = row.run == departedRun
            if (departed && !row.proven) return 0.0
            val total = if (departed) row.uniform else row.total
            val done = when {
                run != row.run -> 0f
                departed -> uniform
                else -> applied
            }
            return total.toDouble() - done
        }

        fun current(next: Request?): Request? =
            if (next != null && Integer.compareUnsigned(next.sequence, latest) <= 0) request else next
    }

    private val mounts = HashMap<Int, Mount>()
    private var incoming: Map<Int, Pair<Int, Request?>>? = null
    private var renewals = SceneNode.EMPTY_INTS
    private var recovering = false
    private var sessionGeneration = 0
    private lateinit var send: (ListReport) -> Unit
    private lateinit var moved: (SceneNode) -> Unit

    /** Decode a complete set, including mounts whose previous request was withdrawn.
     * Commit only after the rest of the publication has passed validation. */
    fun read(scene: SceneState, buf: ByteBuffer, renewed: IntArray = SceneNode.EMPTY_INTS) {
        val next = LinkedHashMap<Int, Pair<Int, Request?>>()
        if (::send.isInitialized || (buf.remaining() >= 4 && buf.getInt(buf.position()) == PLACEMENT_MAGIC)) {
            check(buf.remaining() >= 8 && buf.int == PLACEMENT_MAGIC) { "Invalid EXL2 header" }
            val count = buf.int
            check(count in 0..(buf.remaining() / 12)) { "Invalid EXL2 mount count" }
            repeat(count) {
                check(buf.remaining() >= 12)
                val id = buf.int
                val generation = buf.int
                val node = scene.nodes[id]
                check(node != null && node.isScrollable && node.generation == generation && id !in next)
                // Restore before native views read their positions. Never mutate the accepted mount here.
                if (recovering && sessionGeneration == scene.generation && id !in renewed) {
                    val state = mounts[id]
                    if (state?.generation == generation) {
                        val position = scene.scrollRequests?.get(id)
                        if (position != null) position.writeY = position.top != null && position.top != state.top
                        if (position?.writeY != true) node.scrollY = state.offset
                    }
                }
                val sequence = buf.int
                val request = if (sequence == 0) null else {
                    check(buf.remaining() >= 20)
                    val epoch = buf.int
                    val kind = buf.int
                    val run = buf.int
                    val total = buf.float
                    val uniform = buf.float
                    check(total.isFinite() && uniform.isFinite())
                    check(kind == 0 && run == 0 && total == 0f && uniform == 0f || kind in 1..4 && run != 0)
                    Request(sequence, epoch, kind, run, total, uniform)
                }
                next[id] = generation to request
            }
        }
        incoming = next
        renewals = renewed
    }

    // A refused incremental delta clears the node pool. The next whole scene
    // restores each surviving mount without replaying its answered sequence.
    fun resetOnDecodeFailure() {
        incoming = null
        recovering = true
    }

    fun owns(node: SceneNode) = mounts[node.id]?.generation == node.generation

    // Core has already moved the rows and their quiet interval. Keep the gesture
    // and its reports in platform coordinates until the placement settles.
    fun shownScrollY(scene: SceneState, node: SceneNode): Float {
        val state = mounts[node.id] ?: return node.scrollY
        if (state.gesture == null || state.generation != node.generation) return node.scrollY
        // Native views project the incoming scene before commit.
        val rows = incoming
        val request = if (rows == null) state.request else {
            if (sessionGeneration != scene.generation || node.id in renewals) return node.scrollY
            state.current(rows[node.id]?.second)
        }
        if (request == null || request.end) return node.scrollY
        return (node.scrollY + state.remainder(request)).toFloat().coerceIn(0f, node.maxScrollY)
    }

    fun attach(deliver: (ListReport) -> Unit, invalidate: (SceneNode) -> Unit) {
        send = deliver
        moved = invalidate
    }

    fun commit(scene: SceneState) {
        val rows = incoming ?: return
        if (sessionGeneration != scene.generation) {
            mounts.clear()
            sessionGeneration = scene.generation
        }
        for (id in renewals) mounts.remove(id)
        mounts.keys.retainAll(rows.keys)
        for ((id, row) in rows) {
            val state = mounts[id]?.takeIf { it.generation == row.first }
                ?: Mount(row.first).also { mounts[id] = it }
            state.top = scene.scrollRequests?.get(id)?.top
            val request = state.current(row.second)
            if (request != null) state.latest = request.sequence
            state.request = request
        }
        // A placement can reveal a field and scroll another list synchronously.
        // Reconcile every request before any canvas can report a movement.
        incoming = null
        recovering = false
        for (id in rows.keys) {
            val node = scene.nodes.getValue(id)
            val state = mounts.getValue(id)
            val wroteTop = scene.wroteScroll(id, false)
            if (state.gesture != null && state.gesture !== RestOnCommit && wroteTop && state.offset != node.scrollY) {
                move(scene, node, force = false)
            }
            if (state.gesture === RestOnCommit) rest(scene, id, RestOnCommit)
            else settle(scene, node, state, wroteTop)
        }
    }

    private fun report(scene: SceneState, node: SceneNode) =
        ListReport(scene.revision, node.id, node.generation, node.scrollY.coerceIn(0f, node.maxScrollY), node.maxScrollY)

    fun begin(scene: SceneState, id: Int, gesture: Any) {
        val node = scene.nodes[id] ?: return
        val state = mounts[id]?.takeIf { it.generation == node.generation } ?: return
        state.liveReport = null
        state.gesture = gesture
        state.origin = node.scrollY
        state.scrolled = false
        state.epoch++
        send(report(scene, node).copy(sequence = 0, epoch = state.epoch))
    }

    fun move(scene: SceneState, node: SceneNode, force: Boolean): Boolean {
        val state = mounts[node.id]?.takeIf { it.generation == node.generation } ?: return false
        // Accessibility and reorder steps are discrete user scrolls.
        val discrete = state.gesture == null
        if (discrete) begin(scene, node.id, node)
        if (state.offset != node.scrollY) state.scrolled = true
        state.offset = node.scrollY
        if (discrete) {
            rest(scene, node.id, node)
        } else if (state.liveReport == null &&
            ExactCanvasView.shouldWakeForScroll(shownScrollY(scene, node), node.quietLo, node.quietHi, force)
        ) {
            val report = report(scene, node).copy(live = true)
            state.liveReport = report
            send(report)
        }
        return true
    }

    fun delivered(scene: SceneState, report: ListReport) {
        val state = mounts[report.id] ?: return
        if (state.liveReport !== report) return
        state.liveReport = null
        // The finger can come to a stop outside the window while the owner is busy.
        // Recheck the latest position against the newly published quiet interval.
        val node = scene.nodes[report.id] ?: return
        if (node.generation == state.generation && node.scrollY.coerceIn(0f, node.maxScrollY) != report.offset) {
            move(scene, node, force = false)
        }
    }

    fun rest(scene: SceneState, id: Int, gesture: Any?) {
        val state = mounts[id] ?: return
        if (gesture == null || state.gesture !== gesture) return
        // A sheet can stop a fling before the batch revoking its correction commits.
        // A finger can also lift while a refused delta has left the node pool empty.
        if (recovering || incoming != null) {
            state.gesture = RestOnCommit
            return
        }
        val node = scene.nodes[id] ?: return
        if (node.generation != state.generation) return
        if (abs(node.scrollY - state.origin) > node.height) state.departedEpoch = state.epoch
        state.gesture = null
        state.liveReport = null
        // A stationary drag still settles the planner, but has no scrollend.
        val last = report(scene, node)
        send(last.copy(completed = state.scrolled))
        send(last.copy(sequence = 0, epoch = state.epoch, offset = node.scrollY))
        settle(scene, node, state)
    }

    private fun settle(scene: SceneState, node: SceneNode, state: Mount, wroteTop: Boolean = false) {
        val request = state.request
        val stale = request != null && request.end && Integer.compareUnsigned(request.epoch, state.epoch) < 0
        if (state.gesture != null && !stale) return
        val epoch = state.departedEpoch
        if (request != null && !request.end && epoch != null &&
            (Integer.compareUnsigned(request.epoch, epoch) < 0 || request.epoch == epoch && request.kind > 2)
        ) {
            state.departedRun = request.run
        }
        val departed = request != null && !request.end && request.run == state.departedRun
        val maximum = node.maxScrollY
        val previous = state.maximum
        state.maximum = maximum
        val old = node.scrollY
        if (state.gesture == null) {
            val target = when {
                stale || request == null -> old
                request.end -> maximum
                else -> {
                    val shift = state.remainder(request)
                    state.run = request.run
                    state.uniform = request.uniform
                    state.applied = if (departed) request.uniform else request.total
                    (old + shift).toFloat()
                }
            }.coerceIn(0f, maximum)
            if (old != target) node.scrollY = target
        }
        val stationary = state.offset == node.scrollY && old == node.scrollY
        state.offset = node.scrollY
        if (!wroteTop && request == null && stationary && previous == maximum) return
        val observed = report(scene, node)
        if (request != null) {
            state.request = null
            send(observed.copy(sequence = request.sequence, epoch = state.epoch,
                run = state.run, applied = state.applied, cancelled = stale || departed))
        }
        // Acknowledge before reporting the observed position so core recognises the echo.
        if (!stale && !departed || old != node.scrollY) send(observed)
        // Retire the request before a field reveal can call back into placement.
        if (old != node.scrollY) moved(node)
    }
}
