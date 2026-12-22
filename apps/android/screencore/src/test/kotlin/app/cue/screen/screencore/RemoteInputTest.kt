package app.cue.screen.screencore

import app.cue.screen.screencore.InputCommand.Click
import app.cue.screen.screencore.InputCommand.Key
import app.cue.screen.screencore.InputCommand.Move
import app.cue.screen.screencore.InputCommand.Scroll
import app.cue.screen.screencore.InputCommand.Series
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import kotlin.math.abs
import kotlin.math.ln

class RemoteInputTest {

    private val input = RemoteInput()

    // The main display of 1470 × 923 points at 2x, whole in a view of half its pixels: a view
    // pixel is two of the display's, and one of its points.
    private val fit = RemoteMapping(
        Viewport.fit(ViewRect(0.0, 0.0, 1470.0, 923.0), 2940, 1846),
        PixelRect(0, 0, 2940, 1846),
        density = 2.0,
    )

    private fun handle(gesture: Gesture, mapping: RemoteMapping? = fit, time: Long = 0) =
        input.handle(gesture, mapping, time)

    // The same display in a taller view: black 100 pixels high above it and below it.
    private fun letterboxed() = RemoteMapping(
        Viewport.fit(ViewRect(0.0, 0.0, 1470.0, 1123.0), 2940, 1846),
        PixelRect(0, 0, 2940, 1846),
        density = 2.0,
    )

    // Where the fingers are.

    @Test
    fun `a tap moves the pointer to the pixel under it, then presses and releases there`() {
        assertEquals(
            listOf(Move(200, 101, 0), Click(200, 101, CueButton.LEFT, 1), Click(200, 101, 0, 1)),
            handle(Gesture.Click(100.4, 50.7, PointerButton.LEFT, 1)),
        )
    }

    @Test
    fun `a two-finger tap right-clicks`() {
        assertEquals(
            listOf(Move(20, 40, 0), Click(20, 40, CueButton.RIGHT, 1), Click(20, 40, 0, 1)),
            handle(Gesture.Click(10.0, 20.0, PointerButton.RIGHT, 1)),
        )
    }

    @Test
    fun `taps in a row carry their count, at most the seven the message holds`() {
        assertEquals(Click(0, 0, CueButton.LEFT, 2), handle(Gesture.Click(0.0, 0.0, PointerButton.LEFT, 2))[1])
        assertEquals(Click(0, 0, CueButton.LEFT, 3), handle(Gesture.Click(0.0, 0.0, PointerButton.LEFT, 3))[1])
        assertEquals(Click(0, 0, CueButton.LEFT, 7), handle(Gesture.Click(0.0, 0.0, PointerButton.LEFT, 9))[1])
    }

    @Test
    fun `at one to one a view pixel is a display pixel, wherever the picture was panned`() {
        val oneToOne = Viewport.fit(ViewRect(0.0, 0.0, 1470.0, 923.0), 2940, 1846)
            .zoomedBy(2.0, 0.0, 0.0)
            .pannedBy(-300.0, -200.0)
        assertEquals(1.0, oneToOne.scale)
        val mapping = RemoteMapping(oneToOne, PixelRect(0, 0, 2940, 1846), 2.0)
        assertEquals(FramebufferPoint(400, 250), mapping.point(100.0, 50.0))
        assertEquals(0.5, mapping.pointsPerViewPixel)
    }

    @Test
    fun `a second display's pixels lie where it is in the framebuffer`() {
        val second = RemoteMapping(
            Viewport.fit(ViewRect(0.0, 0.0, 960.0, 540.0), 1920, 1080),
            PixelRect(2940, 0, 1920, 1080),
            density = 1.0,
        )
        assertEquals(FramebufferPoint(3140, 100), second.point(100.0, 50.0))
        assertNull(second.point(5000.0, 5000.0), "beside")
        assertEquals(FramebufferPoint(2940 + 1919, 1079), second.nearest(5000.0, 5000.0))
        assertEquals(FramebufferPoint(2940, 0), second.nearest(-5.0, -5.0))
        assertEquals(2.0, second.pointsPerViewPixel)
    }

    @Test
    fun `the cutout's offset is the view's, not the display's`() {
        val mapping = RemoteMapping(
            Viewport.fit(ViewRect(100.0, 0.0, 1570.0, 923.0), 2940, 1846),
            PixelRect(0, 0, 2940, 1846),
            density = 2.0,
        )
        assertEquals(FramebufferPoint(0, 0), mapping.point(100.0, 0.0))
    }

    @Test
    fun `nothing goes to the Mac without a picture, or with a viewport of another one`() {
        assertTrue(handle(Gesture.Click(1.0, 1.0, PointerButton.LEFT, 1), mapping = null).isEmpty())
        val stale = RemoteMapping(fit.viewport, PixelRect(0, 0, 1920, 1080), 1.0)
        assertNull(stale.point(1.0, 1.0))
        assertTrue(handle(Gesture.DragStart(1.0, 1.0, 1), mapping = stale).isEmpty())
    }

    @Test
    fun `a tap, a long press or a scroll beside the picture sends nothing`() {
        val boxed = letterboxed()
        assertTrue(handle(Gesture.Click(700.0, 50.0, PointerButton.LEFT, 1), boxed).isEmpty(), "above it")
        assertTrue(handle(Gesture.Click(700.0, 1073.0, PointerButton.RIGHT, 1), boxed).isEmpty(), "below it")
        assertTrue(handle(Gesture.DragStart(700.0, 99.0, 1), boxed).isEmpty())
        assertTrue(handle(Gesture.DragMove(700.0, 500.0), boxed).isEmpty(), "no drag began")
        assertFalse(input.isDragging)
        assertTrue(handle(Gesture.ScrollStart(700.0, 1023.0), boxed).isEmpty())
        assertTrue(handle(Gesture.Scroll(0.0, 50.0), boxed).isEmpty(), "no scroll began")
        assertEquals(
            listOf(Move(0, 0, 0), Click(0, 0, CueButton.LEFT, 1), Click(0, 0, 0, 1)),
            handle(Gesture.Click(0.0, 100.0, PointerButton.LEFT, 1), boxed),
            "its first row of pixels",
        )
    }

    @Test
    fun `a drag that leaves the picture holds the pointer at its edge`() {
        val boxed = letterboxed()
        handle(Gesture.DragStart(700.0, 500.0, 1), boxed)
        assertEquals(listOf(Move(1400, 0, CueButton.LEFT)), handle(Gesture.DragMove(700.0, 20.0), boxed))
        assertEquals(listOf(Move(1400, 1845, CueButton.LEFT)), handle(Gesture.DragMove(700.0, 1100.0), boxed))
        assertEquals(listOf(Click(1400, 1845, 0, 1)), handle(Gesture.DragEnd, boxed))
    }

    @Test
    fun `the gestures that stay on this side send nothing`() {
        listOf(Gesture.Pan(1.0, 1.0), Gesture.Zoom(2.0, 0.0, 0.0), Gesture.Settle(0.0, 0.0), Gesture.Restore)
            .forEach { assertTrue(handle(it).isEmpty(), "$it") }
    }

    // Dragging.

    @Test
    fun `a drag holds the left button from its press to its release, with the press's count`() {
        assertEquals(
            listOf(Move(20, 20, 0), Click(20, 20, CueButton.LEFT, 2)),
            handle(Gesture.DragStart(10.0, 10.0, 2)),
        )
        assertEquals(listOf(Move(60, 80, CueButton.LEFT)), handle(Gesture.DragMove(30.0, 40.0)))
        assertTrue(handle(Gesture.DragMove(30.2, 40.2)).isEmpty(), "the same pixel")
        assertTrue(handle(Gesture.DragStart(1.0, 1.0, 1)).isEmpty(), "already held")
        assertEquals(listOf(Click(60, 80, 0, 2)), handle(Gesture.DragEnd))
        assertTrue(handle(Gesture.DragEnd).isEmpty(), "released once")
        assertTrue(handle(Gesture.DragMove(50.0, 50.0)).isEmpty(), "no drag")
    }

    @Test
    fun `a drag that loses its picture still releases where the pointer was`() {
        handle(Gesture.DragStart(10.0, 10.0, 1))
        assertTrue(handle(Gesture.DragMove(30.0, 40.0), mapping = null).isEmpty())
        assertEquals(listOf(Click(20, 20, 0, 1)), handle(Gesture.DragEnd, mapping = null))
    }

    // Scrolling.

    @Test
    fun `a scroll is a trackpad's gesture at the point where the fingers came down`() {
        assertEquals(listOf(Move(300, 200, 0)), handle(Gesture.ScrollStart(150.0, 100.0)))
        assertEquals(
            listOf(Series(true, 300, 200), scroll(0, -30, CueGesturePhase.BEGAN)),
            handle(Gesture.Scroll(0.0, -30.0)),
        )
        assertEquals(listOf(scroll(0, -12, CueGesturePhase.CHANGED)), handle(Gesture.Scroll(4.0, -12.0)))
        assertEquals(
            listOf(scroll(0, 0, CueGesturePhase.ENDED), Series(false, 300, 200)),
            handle(Gesture.ScrollEnd(0.0, 0.0)),
        )
        assertFalse(input.isCoasting)
    }

    @Test
    fun `the fingers move what is under them by as many of the Mac's points`() {
        val zoomed = RemoteMapping(fit.viewport.zoomedBy(4.0, 0.0, 0.0), fit.source, 2.0)
        assertEquals(0.25, zoomed.pointsPerViewPixel)
        handle(Gesture.ScrollStart(10.0, 10.0), mapping = zoomed)
        val corner = FramebufferPoint(5, 5)
        assertEquals(scroll(0, 10, CueGesturePhase.BEGAN, at = corner), handle(Gesture.Scroll(0.0, 40.0))[1])
    }

    @Test
    fun `less than a point is carried over to the next move`() {
        val zoomed = RemoteMapping(fit.viewport.zoomedBy(4.0, 0.0, 0.0), fit.source, 2.0)
        handle(Gesture.ScrollStart(0.0, 0.0), mapping = zoomed)
        assertTrue(handle(Gesture.Scroll(0.0, 3.0)).isEmpty(), "three quarters of a point")
        val origin = FramebufferPoint(0, 0)
        assertEquals(scroll(0, 1, CueGesturePhase.BEGAN, at = origin), handle(Gesture.Scroll(0.0, 2.0))[1])
        assertTrue(handle(Gesture.Scroll(0.0, 2.0)).isEmpty())
        assertEquals(listOf(scroll(0, 1, CueGesturePhase.CHANGED, at = origin)), handle(Gesture.Scroll(0.0, 2.0)))
        assertEquals(listOf(scroll(0, -1, CueGesturePhase.CHANGED, at = origin)), handle(Gesture.Scroll(0.0, -6.0)))
    }

    @Test
    fun `a scroll keeps to the axis it starts on, the vertical one on a tie`() {
        handle(Gesture.ScrollStart(150.0, 100.0))
        assertEquals(scroll(-20, 0, CueGesturePhase.BEGAN), handle(Gesture.Scroll(-20.0, 5.0))[1])
        assertTrue(handle(Gesture.Scroll(0.0, 50.0)).isEmpty(), "nothing on the other axis")
        handle(Gesture.ScrollEnd(0.0, 0.0))

        handle(Gesture.ScrollStart(150.0, 100.0))
        assertEquals(scroll(0, 7, CueGesturePhase.BEGAN), handle(Gesture.Scroll(7.0, 7.0))[1])
    }

    @Test
    fun `a scroll that never makes a whole point sends only the move`() {
        val zoomed = RemoteMapping(fit.viewport.zoomedBy(4.0, 0.0, 0.0), fit.source, 2.0)
        handle(Gesture.ScrollStart(0.0, 0.0), mapping = zoomed)
        assertTrue(handle(Gesture.Scroll(0.0, 1.0)).isEmpty())
        assertTrue(handle(Gesture.ScrollEnd(0.0, 5000.0)).isEmpty())
        assertFalse(input.isCoasting)
        assertTrue(handle(Gesture.ScrollCancel).isEmpty())
    }

    @Test
    fun `a cancelled scroll is cancelled on the Mac and does not coast`() {
        handle(Gesture.ScrollStart(150.0, 100.0))
        handle(Gesture.Scroll(0.0, 30.0))
        assertEquals(
            listOf(scroll(0, 0, CueGesturePhase.CANCELLED), Series(false, 300, 200)),
            handle(Gesture.ScrollCancel),
        )
        assertFalse(input.isCoasting)
    }

    @Test
    fun `a fling coasts on as momentum outside the gesture, until it slows to a stop`() {
        handle(Gesture.ScrollStart(150.0, 100.0))
        handle(Gesture.Scroll(0.0, 30.0))
        handle(Gesture.ScrollEnd(300.0, 2000.0), time = 1000)
        assertTrue(input.isCoasting)

        val frames = (1016L..5000L step 16).flatMap { input.frame(it) }
        assertFalse(input.isCoasting)
        val steps = frames.map { it as Scroll }
        assertTrue(steps.all { it.phase == CueGesturePhase.NONE && !it.gesture && it.dx == 0 && it.x == 300 })
        assertEquals(CueMomentumPhase.BEGAN, steps.first().momentum)
        assertTrue(steps.drop(1).dropLast(1).all { it.momentum == CueMomentumPhase.CHANGED })
        assertEquals(scroll(0, 0, CueGesturePhase.NONE, CueMomentumPhase.ENDED), steps.last())
        // It stops at 10 points a second, the speed's last 0.5 %.
        val travelled = steps.sumOf { it.dy }
        val seconds = -1 / ln(ScrollMomentum.DECELERATION) / 1000
        val stopped = 2000 * seconds * (1 - ScrollMomentum.STOP_SPEED / 2000)
        assertTrue(abs(travelled - stopped) <= 1, "$travelled of $stopped points")
        assertTrue(input.frame(6000).isEmpty())
    }

    @Test
    fun `a new touch stops the coasting at once`() {
        handle(Gesture.ScrollStart(150.0, 100.0))
        handle(Gesture.Scroll(0.0, 30.0))
        handle(Gesture.ScrollEnd(0.0, 3000.0), time = 0)
        input.frame(16)
        assertEquals(
            listOf(scroll(0, 0, CueGesturePhase.NONE, CueMomentumPhase.ENDED)),
            handle(Gesture.Touched),
        )
        assertFalse(input.isCoasting)
        assertTrue(input.frame(32).isEmpty())
        assertTrue(handle(Gesture.Touched).isEmpty())
    }

    @Test
    fun `a touch before the first frame of the coasting ends it without a word`() {
        handle(Gesture.ScrollStart(150.0, 100.0))
        handle(Gesture.Scroll(0.0, 30.0))
        handle(Gesture.ScrollEnd(0.0, 3000.0), time = 0)
        assertTrue(handle(Gesture.Touched).isEmpty())
        assertFalse(input.isCoasting)
    }

    @Test
    fun `the coasting keeps to the gesture's axis`() {
        handle(Gesture.ScrollStart(150.0, 100.0))
        handle(Gesture.Scroll(30.0, 0.0))
        handle(Gesture.ScrollEnd(2000.0, 2000.0), time = 0)
        val steps = (16L..400L step 16).flatMap { input.frame(it) }.map { it as Scroll }
        assertTrue(steps.all { it.dy == 0 } && steps.any { it.dx > 0 })
    }

    @Test
    fun `a fling across the axis of the gesture does not coast`() {
        handle(Gesture.ScrollStart(150.0, 100.0))
        handle(Gesture.Scroll(0.0, 30.0))
        handle(Gesture.ScrollEnd(3000.0, 0.0), time = 0)
        assertFalse(input.isCoasting)
    }

    // Swipes and the end of the picture.

    @Test
    fun `three fingers up are Mission Control, and sideways the space they bring in`() {
        fun chord(key: Int) =
            listOf(Key(Keysym.CONTROL_L, true), Key(key, true), Key(key, false), Key(Keysym.CONTROL_L, false))
        assertEquals(chord(Keysym.UP), handle(Gesture.Swipe(SwipeDirection.UP)))
        assertEquals(chord(Keysym.RIGHT), handle(Gesture.Swipe(SwipeDirection.LEFT)), "the space on the right")
        assertEquals(chord(Keysym.LEFT), handle(Gesture.Swipe(SwipeDirection.RIGHT)), "the space on the left")
        assertEquals(chord(Keysym.UP), handle(Gesture.Swipe(SwipeDirection.UP), mapping = null), "no picture needed")
    }

    @Test
    fun `releasing everything lets go of the button, the scroll and the coasting`() {
        handle(Gesture.DragStart(10.0, 10.0, 1))
        assertEquals(listOf(Click(20, 20, 0, 1)), input.releaseAll())

        handle(Gesture.ScrollStart(150.0, 100.0))
        handle(Gesture.Scroll(0.0, 30.0))
        assertEquals(
            listOf(scroll(0, 0, CueGesturePhase.CANCELLED), Series(false, 300, 200)),
            input.releaseAll(),
        )

        handle(Gesture.ScrollStart(150.0, 100.0))
        handle(Gesture.Scroll(0.0, 30.0))
        handle(Gesture.ScrollEnd(0.0, 3000.0), time = 0)
        input.frame(16)
        assertEquals(
            listOf(scroll(0, 0, CueGesturePhase.NONE, CueMomentumPhase.ENDED)),
            input.releaseAll(),
        )
        assertTrue(input.releaseAll().isEmpty())
    }

    // The coasting and the edges.

    @Test
    fun `the coasting goes ever slower and stops within its bounds`() {
        val momentum = ScrollMomentum(0.0, 1000.0, 100)
        assertEquals(0.0, momentum.offsetAt(100).y)
        assertEquals(0.0, momentum.offsetAt(50).y, "nothing before it starts")
        val first = momentum.offsetAt(116).y
        val later = momentum.offsetAt(1016).y - momentum.offsetAt(1000).y
        assertTrue(first > later && later > 0)
        assertEquals(1000.0 * ScrollMomentum.DECELERATION, momentum.speedAt(101), 1e-6)
        assertFalse(momentum.isOver(1000))
        assertTrue(momentum.isOver(100 + ScrollMomentum.MAX_DURATION))
        assertEquals(momentum.offsetAt(100 + ScrollMomentum.MAX_DURATION), momentum.offsetAt(100_000))
        assertTrue(ScrollMomentum(0.0, 5.0, 0).isOver(0), "too slow to coast")
    }

    @Test
    fun `a drag near an edge moves the picture to bring in what lies beyond it`() {
        val area = ViewRect(0.0, 0.0, 1000.0, 500.0)
        assertEquals(Point(0.0, 0.0), EdgePan.velocity(500.0, 250.0, area, 40.0, 800.0))
        assertEquals(Point(800.0, 0.0), EdgePan.velocity(0.0, 250.0, area, 40.0, 800.0))
        assertEquals(Point(-400.0, 0.0), EdgePan.velocity(980.0, 250.0, area, 40.0, 800.0))
        assertEquals(Point(0.0, -800.0), EdgePan.velocity(500.0, 600.0, area, 40.0, 800.0), "beyond the edge")
        assertEquals(Point(200.0, 200.0), EdgePan.velocity(30.0, 30.0, area, 40.0, 800.0), "a corner")
        assertEquals(Point(0.0, 0.0), EdgePan.velocity(0.0, 0.0, area, 0.0, 800.0))
    }

    private fun scroll(
        dx: Int,
        dy: Int,
        phase: Int,
        momentum: Int = CueMomentumPhase.NONE,
        at: FramebufferPoint = FramebufferPoint(300, 200),
    ) = Scroll(dx, dy, at.x, at.y, phase, momentum, gesture = momentum == CueMomentumPhase.NONE)
}
