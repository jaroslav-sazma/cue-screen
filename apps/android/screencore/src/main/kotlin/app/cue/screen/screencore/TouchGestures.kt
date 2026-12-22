package app.cue.screen.screencore

import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.max

// A finger on the screen, in the view's pixels; `id` stays the same while it is down.
data class TouchPointer(val id: Int, val x: Double, val y: Double)

// One change of the fingers as a MotionEvent reports it, in the view's pixels and in milliseconds
// of the clock the events and the timers share. `pointers` are every finger the event holds, the
// one coming down or going up included, which `changed` names.
data class TouchEvent(val kind: Kind, val time: Long, val pointers: List<TouchPointer>, val changed: Int = NONE) {
    enum class Kind { DOWN, MOVE, UP, CANCEL }

    companion object {
        const val NONE = -1
    }
}

// The platform's measures of a touch: distances in view pixels, times in milliseconds, speeds in
// view pixels a second.
data class GestureConfig(
    val touchSlop: Double,
    val longPressTimeout: Long,
    val doubleTapTimeout: Long,
    val swipeDistance: Double,
    val minFlingVelocity: Double,
    val maxFlingVelocity: Double,
    val decisionWindow: Long = DECISION_WINDOW,
) {
    companion object {
        // Fingers that land together land within this of one another.
        const val DECISION_WINDOW = 100L
    }
}

enum class PointerButton(val mask: Int) {
    LEFT(CueButton.LEFT),
    RIGHT(CueButton.RIGHT),
}

// Which way the fingers went.
enum class SwipeDirection { UP, LEFT, RIGHT }

// What the fingers did: the first four move the picture on this side, the others go to the Mac,
// at points of the view.
sealed interface Gesture {
    data class Pan(val dx: Double, val dy: Double) : Gesture

    data class Zoom(val factor: Double, val focusX: Double, val focusY: Double) : Gesture

    // A pinch ended at this focus.
    data class Settle(val focusX: Double, val focusY: Double) : Gesture

    // The system took the touch: the picture goes back to where it was when the fingers came down.
    data object Restore : Gesture

    // A finger came down on a screen without one; whatever coasts stops.
    data object Touched : Gesture

    data class Click(val x: Double, val y: Double, val button: PointerButton, val count: Int) : Gesture

    // A long press: the left button goes down here and stays down until DragEnd.
    data class DragStart(val x: Double, val y: Double, val count: Int) : Gesture

    data class DragMove(val x: Double, val y: Double) : Gesture

    data object DragEnd : Gesture

    // Two fingers scroll what lies under the point between them where they came down.
    data class ScrollStart(val x: Double, val y: Double) : Gesture

    data class Scroll(val dx: Double, val dy: Double) : Gesture

    // The fingers lifted, moving at this speed, 0 when they had stopped or were slow.
    data class ScrollEnd(val velocityX: Double, val velocityY: Double) : Gesture

    data object ScrollCancel : Gesture

    data class Swipe(val direction: SwipeDirection) : Gesture
}

// Turns the fingers into gestures, the way a Mac's trackpad would read them on the picture: one
// finger pans the picture, or taps for a click, or after a long press drags with the button held;
// two pinch the picture or scroll the Mac, or tap for a right click; three swipe. What a touch is
// waits for the fingers that land with the first, until `decisionWindow` has passed since the last
// came down, and for it to move past the slop; a finger that lifts decides it at once. Once
// decided it holds until every finger is up, except that a finger added to a pan pinches, and a
// pinch that loses a finger pans, as both stay on this side. Taps in a row within the double-tap
// timeout, each landing within the touch slop of the first, count up, each clicking where the first
// did: no further, or a click meant for something beside it would land on the first one. A touch
// the system takes ends what it began: a button held is released and a scroll cancelled, and no
// tap clicks; so does a first finger coming down while the last touch never ended, its lift or
// its cancel lost, except that the picture stays where it is and a pinch settles.
//
// A finger that comes down outside `ownArea`, at an edge the system swipes from, never pans: a
// swipe from there shows the system bars or goes back, and the system may leave the touch to the
// app while it does. It still taps and long-presses.
//
// Two timers are the caller's: `deadline` is when `onTime` must be called next, null for none.
@Suppress("TooManyFunctions") // one per state of the touch
class TouchGestures(private val config: GestureConfig) {

    private enum class Mode { IDLE, PENDING, PANNING, PINCHING, SCROLLING, DRAGGING, SWIPING, DONE }

    private data class Tap(val point: Point, val up: Long, val count: Int)

    var ownArea: ViewRect? = null

    private var mode = Mode.IDLE
    private var fromEdge = false

    // In the order they came down.
    private val fingers = LinkedHashMap<Int, Point>()
    private val starts = HashMap<Int, Point>()
    private var firstDown = 0L
    private var lastDown = 0L
    private var windowOpen = false
    private var most = 0
    private var moved = false
    private var lifted = false

    // Where a click of this touch goes and its count: a tap that continues a row clicks where the
    // row began.
    private var pressPoint = Point(0.0, 0.0)
    private var pressCount = 1
    private var lastTap: Tap? = null

    // The fingers a scroll, a drag or a swipe follows, and where they were when it began; for a
    // pinch or a pan the first two fingers down, where they were at the last event.
    private var tracked: List<Int> = emptyList()
    private var origin = Point(0.0, 0.0)
    private var originSpan = 0.0
    private var last: Point? = null
    private var lastSpan = 0.0
    private val velocity = VelocityEstimate()

    val deadline: Long?
        get() = if (mode != Mode.PENDING) {
            null
        } else {
            listOfNotNull(
                (lastDown + config.decisionWindow).takeIf { windowOpen },
                (firstDown + config.longPressTimeout).takeIf { mayLongPress() },
            ).minOrNull()
        }

    fun onEvent(event: TouchEvent): List<Gesture> {
        val out = mutableListOf<Gesture>()
        when (event.kind) {
            TouchEvent.Kind.DOWN -> down(event, out)
            TouchEvent.Kind.MOVE -> moved(event, out)
            TouchEvent.Kind.UP -> up(event, out)
            TouchEvent.Kind.CANCEL -> cancel(out, restore = true)
        }
        return out
    }

    fun onTime(now: Long): List<Gesture> {
        val out = mutableListOf<Gesture>()
        if (mode != Mode.PENDING) return out
        if (windowOpen && now >= lastDown + config.decisionWindow) {
            windowOpen = false
            decide(now, out)
        }
        if (mayLongPress() && now >= firstDown + config.longPressTimeout) startDrag(out)
        return out
    }

    private fun mayLongPress() = mode == Mode.PENDING && most == 1 && !moved && !lifted

    private fun down(event: TouchEvent, out: MutableList<Gesture>) {
        val finger = event.pointers.firstOrNull { it.id == event.changed } ?: return
        if (mode != Mode.IDLE && event.pointers.size == 1) cancel(out, restore = false)
        if (mode == Mode.IDLE) begin(event.time, finger, out)
        follow(event)
        fingers[finger.id] = Point(finger.x, finger.y)
        starts[finger.id] = Point(finger.x, finger.y)
        when (mode) {
            Mode.PENDING -> pendingDown(event.time)
            Mode.PANNING -> {
                mode = Mode.PINCHING
                measure()
            }
            Mode.PINCHING -> measure()
            else -> Unit
        }
    }

    private fun begin(time: Long, finger: TouchPointer, out: MutableList<Gesture>) {
        reset()
        mode = Mode.PENDING
        firstDown = time
        out += Gesture.Touched
        val point = Point(finger.x, finger.y)
        val row = lastTap?.takeIf {
            time - it.up <= config.doubleTapTimeout && distance(it.point, point) <= config.touchSlop
        }
        val own = ownArea
        fromEdge = own != null &&
            (point.x < own.left || point.x >= own.right || point.y < own.top || point.y >= own.bottom)
        pressPoint = row?.point ?: point
        pressCount = row?.count?.plus(1) ?: 1
    }

    private fun pendingDown(time: Long) {
        most = max(most, fingers.size)
        lastDown = time
        windowOpen = true
        when {
            lifted -> finish()
            fingers.size >= SWIPE_FINGERS -> {
                mode = Mode.SWIPING
                lastTap = null
                tracked = fingers.keys.take(SWIPE_FINGERS)
                origin = mean(tracked)
            }
            fingers.size == 2 -> {
                origin = centre()
                originSpan = span()
                velocity.reset()
                velocity.add(time, origin)
            }
        }
    }

    private fun moved(event: TouchEvent, out: MutableList<Gesture>) {
        follow(event)
        when (mode) {
            Mode.PENDING -> pendingMove(event.time, out)
            Mode.PANNING -> pan(out)
            Mode.PINCHING -> pinch(out)
            Mode.SCROLLING -> scroll(event.time, out)
            Mode.DRAGGING -> drag(out)
            Mode.SWIPING -> swipe(atLift = false, out)
            Mode.IDLE, Mode.DONE -> Unit
        }
    }

    private fun pendingMove(time: Long, out: MutableList<Gesture>) {
        noteMoves()
        if (fingers.size == 2 && !lifted) sample(time, centre())
        if (windowOpen && time >= lastDown + config.decisionWindow) windowOpen = false
        if (!windowOpen) {
            decide(time, out)
        } else if (lifted && moved) {
            finish()
        }
    }

    // A finger that lifts closes the window: no finger that comes after it joins the gesture.
    private fun up(event: TouchEvent, out: MutableList<Gesture>) {
        if (mode == Mode.IDLE) return
        moved(event, out)
        if (mode == Mode.PENDING && !lifted) decide(event.time, out)
        val id = event.changed
        if (id in tracked && mode in FOLLOWING) end(event.time, out)
        fingers.remove(id)
        when (mode) {
            Mode.PENDING -> if (fingers.isEmpty()) tapped(event.time, out) else lifted = true
            Mode.PANNING, Mode.PINCHING -> regroup(out)
            else -> Unit
        }
        if (fingers.isEmpty()) reset()
    }

    // A scroll, a drag or a swipe ends with the first of its fingers to lift.
    private fun end(time: Long, out: MutableList<Gesture>) {
        when (mode) {
            Mode.SCROLLING -> {
                val fling = fling(time)
                out += Gesture.ScrollEnd(fling.x, fling.y)
            }
            Mode.DRAGGING -> out += Gesture.DragEnd
            else -> swipe(atLift = true, out)
        }
        finish()
    }

    // A pinch that lost a finger settles and pans on with the other.
    private fun regroup(out: MutableList<Gesture>) {
        if (mode == Mode.PINCHING && fingers.size < 2) {
            last?.let { out += Gesture.Settle(it.x, it.y) }
            mode = Mode.PANNING
        }
        if (fingers.isNotEmpty()) measure()
    }

    private fun cancel(out: MutableList<Gesture>, restore: Boolean) {
        when (mode) {
            Mode.PANNING -> if (restore) out += Gesture.Restore
            Mode.PINCHING -> out += if (restore) Gesture.Restore else Gesture.Settle(centre().x, centre().y)
            Mode.SCROLLING -> out += Gesture.ScrollCancel
            Mode.DRAGGING -> out += Gesture.DragEnd
            else -> Unit
        }
        lastTap = null
        reset()
    }

    // The fingers down at the end of the window, or as one lifts.
    private fun decide(time: Long, out: MutableList<Gesture>) {
        if (lifted) {
            if (moved) finish()
            return
        }
        when (fingers.size) {
            1 -> if (moved && fromEdge) finish() else if (moved) startPan(out)
            2 -> {
                val spanChange = abs(span() - originSpan)
                val shift = distance(centre(), origin)
                if (max(spanChange, shift) > config.touchSlop) {
                    if (spanChange > shift) startPinch(out) else startScroll(time, out)
                }
            }
        }
    }

    // The whole way from where the finger came down, so that the picture keeps up with it.
    private fun startPan(out: MutableList<Gesture>) {
        mode = Mode.PANNING
        lastTap = null
        val (id, now) = fingers.entries.first()
        val start = starts.getValue(id)
        if (now != start) out += Gesture.Pan(now.x - start.x, now.y - start.y)
        last = now
    }

    private fun startPinch(out: MutableList<Gesture>) {
        mode = Mode.PINCHING
        lastTap = null
        val now = centre()
        val span = span()
        if (now != origin) out += Gesture.Pan(now.x - origin.x, now.y - origin.y)
        if (originSpan >= MIN_SPAN && span >= MIN_SPAN && span != originSpan) {
            out += Gesture.Zoom(span / originSpan, now.x, now.y)
        }
        last = now
        lastSpan = span
    }

    private fun startScroll(time: Long, out: MutableList<Gesture>) {
        mode = Mode.SCROLLING
        lastTap = null
        tracked = fingers.keys.take(2)
        out += Gesture.ScrollStart(origin.x, origin.y)
        val now = mean(tracked)
        out += Gesture.Scroll(now.x - origin.x, now.y - origin.y)
        last = now
        sample(time, now)
    }

    private fun startDrag(out: MutableList<Gesture>) {
        mode = Mode.DRAGGING
        lastTap = null
        tracked = listOf(fingers.keys.first())
        out += Gesture.DragStart(pressPoint.x, pressPoint.y, pressCount)
        last = pressPoint
    }

    private fun tapped(time: Long, out: MutableList<Gesture>) {
        lastTap = null
        when {
            moved -> Unit
            most == 1 -> {
                out += Gesture.Click(pressPoint.x, pressPoint.y, PointerButton.LEFT, pressCount)
                lastTap = Tap(pressPoint, time, pressCount)
            }
            most == 2 && time - firstDown < config.longPressTimeout ->
                out += Gesture.Click(origin.x, origin.y, PointerButton.RIGHT, 1)
        }
    }

    private fun pan(out: MutableList<Gesture>) {
        val previous = last ?: return
        val now = centre()
        if (now != previous) out += Gesture.Pan(now.x - previous.x, now.y - previous.y)
        last = now
    }

    private fun pinch(out: MutableList<Gesture>) {
        val previous = last ?: return
        val now = centre()
        val span = span()
        if (now != previous) out += Gesture.Pan(now.x - previous.x, now.y - previous.y)
        if (lastSpan >= MIN_SPAN && span >= MIN_SPAN && span != lastSpan) {
            out += Gesture.Zoom(span / lastSpan, now.x, now.y)
        }
        last = now
        lastSpan = span
    }

    private fun scroll(time: Long, out: MutableList<Gesture>) {
        val previous = last ?: return
        val now = mean(tracked)
        if (now != previous) out += Gesture.Scroll(now.x - previous.x, now.y - previous.y)
        last = now
        sample(time, now)
    }

    // Only where the fingers moved: a lift where they last were says nothing of their speed.
    private fun sample(time: Long, at: Point) {
        if (velocity.last != at) velocity.add(time, at)
    }

    private fun drag(out: MutableList<Gesture>) {
        val now = fingers[tracked.first()] ?: return
        if (now != last) out += Gesture.DragMove(now.x, now.y)
        last = now
    }

    // A swipe goes once its direction is clear, or, short of that, by the way the fingers went
    // when one lifts. Down does nothing.
    private fun swipe(atLift: Boolean, out: MutableList<Gesture>) {
        val now = mean(tracked)
        val dx = now.x - origin.x
        val dy = now.y - origin.y
        val horizontal = abs(dx) > abs(dy)
        val major = max(abs(dx), abs(dy))
        val minor = if (horizontal) abs(dy) else abs(dx)
        val clear = major >= config.swipeDistance && major >= minor * DIRECTION_RATIO
        val atEnd = atLift && major > config.touchSlop && major > minor
        if (!clear && !atEnd) return
        finish()
        val direction = when {
            horizontal && dx < 0 -> SwipeDirection.LEFT
            horizontal -> SwipeDirection.RIGHT
            dy < 0 -> SwipeDirection.UP
            else -> null
        }
        direction?.let { out += Gesture.Swipe(it) }
    }

    private fun fling(time: Long): Point {
        val speed = velocity.at(time)
        val magnitude = hypot(speed.x, speed.y)
        return when {
            magnitude < config.minFlingVelocity || magnitude == 0.0 -> Point(0.0, 0.0)
            magnitude > config.maxFlingVelocity -> {
                val ratio = config.maxFlingVelocity / magnitude
                Point(speed.x * ratio, speed.y * ratio)
            }
            else -> speed
        }
    }

    private fun follow(event: TouchEvent) {
        for (pointer in event.pointers) {
            if (pointer.id in fingers) fingers[pointer.id] = Point(pointer.x, pointer.y)
        }
    }

    private fun noteMoves() {
        moved = moved || fingers.any { (id, at) -> starts[id]?.let { distance(it, at) > config.touchSlop } == true }
    }

    // Whenever the fingers change, the next move measures from where they are then.
    private fun measure() {
        last = centre()
        lastSpan = span()
    }

    // Nothing more until every finger is up.
    private fun finish() {
        mode = Mode.DONE
        lastTap = null
    }

    private fun reset() {
        mode = Mode.IDLE
        fingers.clear()
        starts.clear()
        windowOpen = false
        most = 0
        moved = false
        lifted = false
        tracked = emptyList()
        last = null
        lastSpan = 0.0
        originSpan = 0.0
        velocity.reset()
    }

    // The first two fingers make a pan or a pinch; a third changes nothing.
    private fun centre(): Point = mean(fingers.keys.take(2))

    private fun span(): Double {
        val (a, b) = fingers.values.take(2).takeIf { it.size == 2 } ?: return 0.0
        return distance(a, b)
    }

    private fun mean(ids: List<Int>): Point {
        val points = ids.mapNotNull { fingers[it] }
        if (points.isEmpty()) return last ?: Point(0.0, 0.0)
        return Point(points.sumOf { it.x } / points.size, points.sumOf { it.y } / points.size)
    }

    private companion object {
        // Below this the fingers are too close together to measure a pinch by.
        const val MIN_SPAN = 1.0
        const val SWIPE_FINGERS = 3

        val FOLLOWING = setOf(Mode.SCROLLING, Mode.DRAGGING, Mode.SWIPING)

        // A swipe is clear once it has gone this much further along one axis than along the other.
        const val DIRECTION_RATIO = 2.0

        fun distance(a: Point, b: Point): Double = hypot(a.x - b.x, a.y - b.y)
    }
}

// How fast a point moved at the end, as Android's VelocityTracker reckons it: a straight line
// fitted to the samples of the last 100 ms, and nothing for a point that had stopped before.
internal class VelocityEstimate {

    private data class Sample(val time: Long, val point: Point)

    private val samples = ArrayDeque<Sample>()

    val last: Point? get() = samples.lastOrNull()?.point

    fun reset() = samples.clear()

    fun add(time: Long, point: Point) {
        samples.addLast(Sample(time, point))
        while (samples.size > MAX_SAMPLES || time - samples.first().time > HORIZON) samples.removeFirst()
    }

    // In view pixels a second.
    fun at(time: Long): Point {
        val newest = samples.lastOrNull()
        if (newest == null || samples.size < 2 || time - newest.time > STOPPED) return Point(0.0, 0.0)
        val meanTime = samples.sumOf { (it.time - newest.time).toDouble() } / samples.size
        val meanX = samples.sumOf { it.point.x } / samples.size
        val meanY = samples.sumOf { it.point.y } / samples.size
        var spread = 0.0
        var sumX = 0.0
        var sumY = 0.0
        for (sample in samples) {
            val t = (sample.time - newest.time) - meanTime
            spread += t * t
            sumX += t * (sample.point.x - meanX)
            sumY += t * (sample.point.y - meanY)
        }
        return if (spread == 0.0) Point(0.0, 0.0) else Point(sumX / spread * MILLIS, sumY / spread * MILLIS)
    }

    private companion object {
        const val HORIZON = 100L
        const val STOPPED = 40L
        const val MAX_SAMPLES = 20
        const val MILLIS = 1000.0
    }
}
