package app.cue.screen.screencore

import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.hypot
import kotlin.math.ln
import kotlin.math.max
import kotlin.math.roundToLong

// Where the picture lies in the view: the viewport places `source`, the display's part of the
// framebuffer, of `density` pixels to a point.
class RemoteMapping(val viewport: Viewport, val source: PixelRect, val density: Double) {

    // The framebuffer pixel under a point of the view, null beside the picture; `nearest` the
    // pixel closest to one beside it. Both null while the viewport shows another picture than
    // `source`.
    fun point(x: Double, y: Double): FramebufferPoint? = framebuffer(viewport.remotePixel(x, y))

    fun nearest(x: Double, y: Double): FramebufferPoint? = framebuffer(viewport.nearestRemotePixel(x, y))

    private fun framebuffer(pixel: Pair<Int, Int>?): FramebufferPoint? {
        val shown = viewport.contentWidth == source.width && viewport.contentHeight == source.height
        val (px, py) = pixel?.takeIf { shown } ?: return null
        return FramebufferPoint(source.x + px, source.y + py)
    }

    // The Mac's points a move of one view pixel stands for, so that what scrolls under the fingers
    // follows them.
    val pointsPerViewPixel: Double
        get() {
            val pixels = if (density.isFinite() && density > 0) density else 1.0
            return 1.0 / (viewport.scale * pixels)
        }
}

// The gestures as the Mac receives them: a click moves the pointer first and goes as a press and
// a release with the tap's count, a drag holds the left button, a scroll is a trackpad's, held to
// the axis it starts on, in the Mac's points with whatever is short of a whole point carried
// over, inside a gesture series, with the momentum after a fling, and a three-finger swipe is the
// keyboard's shortcut for it: Control-Up for Mission Control, and Control-Right for the fingers
// going left, to the space on the right, as natural scrolling turns them, Control-Left the other
// way. A click, a drag or a scroll that starts beside the picture sends nothing; a drag that
// leaves it holds the pointer at its edge. Momentum is stepped by `frame` at each frame while
// `isCoasting`, and stops at the next touch.
@Suppress("TooManyFunctions") // one per gesture
class RemoteInput {

    private enum class Axis { HORIZONTAL, VERTICAL }

    private var buttons = 0
    private var dragClicks = 1
    private var lastPoint: FramebufferPoint? = null

    private var scrollPoint: FramebufferPoint? = null
    private var scrollScale = 0.0
    private var axis: Axis? = null
    private var began = false
    private var carryX = 0.0
    private var carryY = 0.0

    private var coast: ScrollMomentum? = null
    private var coastBegan = false
    private var coastSentX = 0L
    private var coastSentY = 0L

    val isCoasting: Boolean get() = coast != null
    val isDragging: Boolean get() = (buttons and CueButton.LEFT) != 0

    // `time` in milliseconds of the clock of `frame`.
    fun handle(gesture: Gesture, mapping: RemoteMapping?, time: Long): List<InputCommand> = when (gesture) {
        Gesture.Touched -> stopCoasting()
        is Gesture.Click -> click(gesture, mapping)
        is Gesture.DragStart -> dragStart(gesture, mapping)
        is Gesture.DragMove -> dragMove(gesture, mapping)
        Gesture.DragEnd -> dragEnd()
        is Gesture.ScrollStart -> scrollStart(gesture, mapping)
        is Gesture.Scroll -> scroll(gesture)
        is Gesture.ScrollEnd -> scrollEnd(gesture, time)
        Gesture.ScrollCancel -> scrollCancel()
        is Gesture.Swipe -> swipe(gesture.direction)
        is Gesture.Pan, is Gesture.Zoom, is Gesture.Settle, Gesture.Restore -> emptyList()
    }

    // When the picture goes away: no button stays down and no scroll stays open on the Mac.
    fun releaseAll(): List<InputCommand> = stopCoasting() + scrollCancel() + dragEnd()

    fun frame(time: Long): List<InputCommand> {
        val momentum = coast
        val point = scrollPoint
        if (momentum == null || point == null) return stopCoasting()
        val over = momentum.isOver(time)
        val offset = momentum.offsetAt(time)
        val x = offset.x.roundToLong()
        val y = offset.y.roundToLong()
        val dx = (x - coastSentX).toInt()
        val dy = (y - coastSentY).toInt()
        coastSentX = x
        coastSentY = y
        val out = mutableListOf<InputCommand>()
        if (dx != 0 || dy != 0) {
            val phase = if (coastBegan) CueMomentumPhase.CHANGED else CueMomentumPhase.BEGAN
            coastBegan = true
            out += InputCommand.Scroll(dx, dy, point.x, point.y, CueGesturePhase.NONE, phase, gesture = false, buttons)
        }
        if (over) out += stopCoasting()
        return out
    }

    private fun click(click: Gesture.Click, mapping: RemoteMapping?): List<InputCommand> {
        val point = mapping?.point(click.x, click.y) ?: return emptyList()
        lastPoint = point
        val clicks = clicks(click.count)
        val pressed = buttons or click.button.mask
        return listOf(
            InputCommand.Move(point.x, point.y, buttons),
            InputCommand.Click(point.x, point.y, pressed, clicks),
            InputCommand.Click(point.x, point.y, buttons, clicks),
        )
    }

    private fun dragStart(drag: Gesture.DragStart, mapping: RemoteMapping?): List<InputCommand> {
        val point = mapping?.point(drag.x, drag.y)?.takeUnless { isDragging } ?: return emptyList()
        lastPoint = point
        val move = InputCommand.Move(point.x, point.y, buttons)
        buttons = buttons or CueButton.LEFT
        dragClicks = clicks(drag.count)
        return listOf(move, InputCommand.Click(point.x, point.y, buttons, dragClicks))
    }

    private fun dragMove(drag: Gesture.DragMove, mapping: RemoteMapping?): List<InputCommand> {
        val point = mapping?.nearest(drag.x, drag.y)?.takeIf { isDragging && it != lastPoint } ?: return emptyList()
        lastPoint = point
        return listOf(InputCommand.Move(point.x, point.y, buttons))
    }

    // Where the pointer was last, so that the button never stays down on the Mac.
    private fun dragEnd(): List<InputCommand> {
        val held = isDragging
        buttons = buttons and CueButton.LEFT.inv()
        val point = lastPoint?.takeIf { held } ?: return emptyList()
        return listOf(InputCommand.Click(point.x, point.y, buttons, dragClicks))
    }

    // The pointer goes where the fingers came down, and the gesture scrolls there throughout.
    private fun scrollStart(start: Gesture.ScrollStart, mapping: RemoteMapping?): List<InputCommand> {
        val out = scrollCancel().toMutableList()
        val point = mapping?.point(start.x, start.y) ?: return out
        scrollPoint = point
        scrollScale = mapping.pointsPerViewPixel
        lastPoint = point
        axis = null
        carryX = 0.0
        carryY = 0.0
        out += InputCommand.Move(point.x, point.y, buttons)
        return out
    }

    // A gesture begins with its first whole point, on the axis it moves more on, the vertical one
    // on a tie, and sends nothing on the other until its momentum ends.
    private fun scroll(scroll: Gesture.Scroll): List<InputCommand> {
        val point = scrollPoint?.takeIf { coast == null } ?: return emptyList()
        if (axis == null && (scroll.dx != 0.0 || scroll.dy != 0.0)) {
            axis = if (abs(scroll.dx) > abs(scroll.dy)) Axis.HORIZONTAL else Axis.VERTICAL
        }
        carryX += if (axis == Axis.HORIZONTAL) scroll.dx * scrollScale else 0.0
        carryY += if (axis == Axis.VERTICAL) scroll.dy * scrollScale else 0.0
        val dx = carryX.toInt()
        val dy = carryY.toInt()
        carryX -= dx
        carryY -= dy
        val out = mutableListOf<InputCommand>()
        if (dx != 0 || dy != 0) {
            if (!began) out += InputCommand.Series(begin = true, point.x, point.y)
            val phase = if (began) CueGesturePhase.CHANGED else CueGesturePhase.BEGAN
            began = true
            out += InputCommand.Scroll(dx, dy, point.x, point.y, phase, CueMomentumPhase.NONE, gesture = true, buttons)
        }
        return out
    }

    private fun scrollEnd(end: Gesture.ScrollEnd, time: Long): List<InputCommand> {
        val point = scrollPoint?.takeIf { began }
        if (point == null) {
            scrollPoint = null
            return emptyList()
        }
        val out = endGesture(point, CueGesturePhase.ENDED)
        val vx = if (axis == Axis.HORIZONTAL) end.velocityX * scrollScale else 0.0
        val vy = if (axis == Axis.VERTICAL) end.velocityY * scrollScale else 0.0
        if (hypot(vx, vy) >= ScrollMomentum.STOP_SPEED) {
            coast = ScrollMomentum(vx, vy, time)
            coastBegan = false
            coastSentX = 0
            coastSentY = 0
        } else {
            scrollPoint = null
        }
        return out
    }

    private fun scrollCancel(): List<InputCommand> {
        val point = scrollPoint
        if (coast != null || point == null) return emptyList()
        scrollPoint = null
        return if (began) endGesture(point, CueGesturePhase.CANCELLED) else emptyList()
    }

    private fun endGesture(point: FramebufferPoint, phase: Int): List<InputCommand> {
        began = false
        return listOf(
            InputCommand.Scroll(0, 0, point.x, point.y, phase, CueMomentumPhase.NONE, gesture = true, buttons),
            InputCommand.Series(begin = false, point.x, point.y),
        )
    }

    private fun stopCoasting(): List<InputCommand> {
        if (coast == null) return emptyList()
        val point = scrollPoint?.takeIf { coastBegan }
        coast = null
        scrollPoint = null
        coastBegan = false
        return listOfNotNull(
            point?.let {
                InputCommand.Scroll(0, 0, it.x, it.y, CueGesturePhase.NONE, CueMomentumPhase.ENDED, false, buttons)
            },
        )
    }

    private fun swipe(direction: SwipeDirection): List<InputCommand> {
        val key = when (direction) {
            SwipeDirection.UP -> Keysym.UP
            SwipeDirection.LEFT -> Keysym.RIGHT
            SwipeDirection.RIGHT -> Keysym.LEFT
        }
        return listOf(
            InputCommand.Key(Keysym.CONTROL_L, true),
            InputCommand.Key(key, true),
            InputCommand.Key(key, false),
            InputCommand.Key(Keysym.CONTROL_L, false),
        )
    }

    private companion object {
        // The click message carries a count from 1 to 7.
        const val MAX_CLICKS = 7

        fun clicks(count: Int): Int = count.coerceIn(1, MAX_CLICKS)
    }
}

// The coasting after a fling, as a scroll view on the Mac decelerates: the speed falls by 0.2 %
// every millisecond, and the coasting stops once it is below `STOP_SPEED` or after `MAX_DURATION`.
// Velocities in points a second, times in milliseconds.
class ScrollMomentum(val velocityX: Double, val velocityY: Double, val start: Long) {

    // How far it has gone, in points.
    fun offsetAt(time: Long): Point {
        val elapsed = elapsed(time)
        val travelled = TIME_CONSTANT / MILLIS * (1 - exp(-elapsed / TIME_CONSTANT))
        return Point(velocityX * travelled, velocityY * travelled)
    }

    fun speedAt(time: Long): Double = hypot(velocityX, velocityY) * exp(-elapsed(time) / TIME_CONSTANT)

    fun isOver(time: Long): Boolean = elapsed(time) >= MAX_DURATION || speedAt(time) < STOP_SPEED

    private fun elapsed(time: Long): Double = (time - start).coerceIn(0, MAX_DURATION).toDouble()

    companion object {
        const val DECELERATION = 0.998
        const val STOP_SPEED = 10.0
        const val MAX_DURATION = 3000L
        private const val MILLIS = 1000.0
        private val TIME_CONSTANT = -1 / ln(DECELERATION)
    }
}

// While a drag's finger is within `zone` of an edge of the area, the picture moves the other way
// to bring what lies beyond that edge under it: faster the closer the finger, at most `maxSpeed`
// view pixels a second.
object EdgePan {
    fun velocity(x: Double, y: Double, area: ViewRect, zone: Double, maxSpeed: Double): Point {
        if (area.isEmpty || zone <= 0) return Point(0.0, 0.0)
        fun axis(position: Double, start: Double, end: Double): Double {
            val depth = max(start + zone - position, 0.0) - max(position - (end - zone), 0.0)
            return (depth / zone).coerceIn(-1.0, 1.0) * maxSpeed
        }
        return Point(axis(x, area.left, area.right), axis(y, area.top, area.bottom))
    }
}
