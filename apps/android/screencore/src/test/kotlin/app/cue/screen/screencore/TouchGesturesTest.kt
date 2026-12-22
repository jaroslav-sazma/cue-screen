package app.cue.screen.screencore

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.params.ParameterizedTest
import org.junit.jupiter.params.provider.CsvSource
import kotlin.math.hypot

class TouchGesturesTest {

    private val gestures = TouchGestures(CONFIG)
    private val fingers = LinkedHashMap<Int, TouchPointer>()

    private fun down(time: Long, id: Int, x: Double, y: Double): List<Gesture> {
        fingers[id] = TouchPointer(id, x, y)
        return gestures.onEvent(TouchEvent(TouchEvent.Kind.DOWN, time, fingers.values.toList(), id))
    }

    private fun move(time: Long, vararg moves: Pair<Int, Point>): List<Gesture> {
        for ((id, at) in moves) fingers[id] = TouchPointer(id, at.x, at.y)
        return gestures.onEvent(TouchEvent(TouchEvent.Kind.MOVE, time, fingers.values.toList()))
    }

    // Every finger by the same offset from where it is.
    private fun moveAll(time: Long, dx: Double, dy: Double): List<Gesture> {
        val moves = fingers.values.map { it.id to Point(it.x + dx, it.y + dy) }.toTypedArray()
        return move(time, *moves)
    }

    private fun up(time: Long, id: Int): List<Gesture> {
        val event = TouchEvent(TouchEvent.Kind.UP, time, fingers.values.toList(), id)
        fingers.remove(id)
        return gestures.onEvent(event)
    }

    private fun cancel(time: Long): List<Gesture> {
        fingers.clear()
        return gestures.onEvent(TouchEvent(TouchEvent.Kind.CANCEL, time, emptyList()))
    }

    private fun tap(time: Long, x: Double, y: Double, length: Long = 60): List<Gesture> =
        down(time, 0, x, y) + up(time + length, 0)

    private fun remote(gestures: List<Gesture>) = gestures.filterNot { it == Gesture.Touched }

    // One finger.

    @Test
    fun `a tap clicks where the finger came down`() {
        assertEquals(listOf(Gesture.Touched), down(0, 0, 100.0, 200.0))
        assertEquals(listOf(Gesture.Click(100.0, 200.0, PointerButton.LEFT, 1)), up(80, 0))
    }

    @Test
    fun `a tap may wander within the slop`() {
        down(0, 0, 100.0, 200.0)
        assertTrue(move(30, 0 to Point(106.0, 207.0)).isEmpty())
        assertTrue(gestures.onTime(100).isEmpty(), "within the slop, nothing pans")
        assertEquals(listOf(Gesture.Click(100.0, 200.0, PointerButton.LEFT, 1)), up(150, 0))
    }

    @Test
    fun `a finger that went past the slop and came back does not click`() {
        down(0, 0, 100.0, 200.0)
        move(20, 0 to Point(130.0, 200.0))
        move(40, 0 to Point(100.0, 200.0))
        assertTrue(up(60, 0).isEmpty(), "a pan back to where it began")
    }

    @Test
    fun `quick taps count up, each clicking where the first did`() {
        assertEquals(listOf(Gesture.Click(100.0, 100.0, PointerButton.LEFT, 1)), remote(tap(0, 100.0, 100.0)))
        assertEquals(listOf(Gesture.Click(100.0, 100.0, PointerButton.LEFT, 2)), remote(tap(200, 105.0, 93.0)))
        assertEquals(listOf(Gesture.Click(100.0, 100.0, PointerButton.LEFT, 3)), remote(tap(400, 93.0, 107.0)))
        assertEquals(listOf(Gesture.Click(100.0, 100.0, PointerButton.LEFT, 4)), remote(tap(600, 100.0, 100.0)))
    }

    @Test
    fun `a tap after the double-tap timeout starts a new row`() {
        tap(0, 100.0, 100.0)
        // The first tap lifted at 60, so the next may come down until 360.
        assertEquals(listOf(Gesture.Click(100.0, 100.0, PointerButton.LEFT, 2)), remote(tap(360, 100.0, 100.0)))
        assertEquals(listOf(Gesture.Click(100.0, 100.0, PointerButton.LEFT, 1)), remote(tap(721, 100.0, 100.0)))
    }

    @Test
    fun `a tap beyond the touch slop of the first starts a new row, clicking where it lands`() {
        tap(0, 100.0, 100.0)
        assertEquals(listOf(Gesture.Click(111.0, 100.0, PointerButton.LEFT, 1)), remote(tap(200, 111.0, 100.0)))
        assertEquals(listOf(Gesture.Click(111.0, 100.0, PointerButton.LEFT, 2)), remote(tap(400, 104.0, 107.0)))
        assertEquals(listOf(Gesture.Click(100.0, 100.0, PointerButton.LEFT, 1)), remote(tap(600, 100.0, 100.0)))
    }

    @Test
    fun `a pan between taps breaks the row`() {
        tap(0, 100.0, 100.0)
        down(150, 0, 100.0, 100.0)
        move(170, 0 to Point(140.0, 100.0))
        gestures.onTime(250)
        up(260, 0)
        assertEquals(listOf(Gesture.Click(100.0, 100.0, PointerButton.LEFT, 1)), remote(tap(300, 100.0, 100.0)))
    }

    @Test
    fun `one finger pans once the window has passed, the whole way from where it came down`() {
        down(0, 0, 100.0, 100.0)
        assertEquals(100L, gestures.deadline, "the window first")
        assertTrue(move(40, 0 to Point(130.0, 110.0)).isEmpty(), "another finger may still come")
        assertEquals(listOf(Gesture.Pan(30.0, 10.0)), gestures.onTime(100))
        assertNull(gestures.deadline)
        assertEquals(listOf(Gesture.Pan(-5.0, 7.0)), move(120, 0 to Point(125.0, 117.0)))
        assertTrue(up(140, 0).isEmpty(), "a pan settles nothing and clicks nothing")
    }

    @Test
    fun `a finger that moves past the slop after the window pans at once`() {
        down(0, 0, 100.0, 100.0)
        assertTrue(gestures.onTime(100).isEmpty())
        assertEquals(400L, gestures.deadline, "then the long press")
        assertTrue(move(200, 0 to Point(105.0, 100.0)).isEmpty())
        assertEquals(listOf(Gesture.Pan(15.0, 0.0)), move(220, 0 to Point(115.0, 100.0)))
    }

    @Test
    fun `a flick that lifts within the window still pans, to where it lifted`() {
        down(0, 0, 100.0, 100.0)
        move(30, 0 to Point(160.0, 100.0))
        val event = TouchEvent(TouchEvent.Kind.UP, 50, listOf(TouchPointer(0, 180.0, 100.0)), 0)
        fingers.clear()
        assertEquals(listOf(Gesture.Pan(80.0, 0.0)), gestures.onEvent(event))
    }

    @Test
    fun `a long press drags with the button held from where it came down`() {
        down(0, 0, 100.0, 100.0)
        move(200, 0 to Point(104.0, 103.0))
        assertTrue(gestures.onTime(399).isEmpty())
        assertEquals(listOf(Gesture.DragStart(100.0, 100.0, 1)), gestures.onTime(400))
        assertNull(gestures.deadline)
        assertEquals(listOf(Gesture.DragMove(150.0, 160.0)), move(450, 0 to Point(150.0, 160.0)))
        assertTrue(move(460, 0 to Point(150.0, 160.0)).isEmpty(), "no move, no drag")
        assertEquals(listOf(Gesture.DragMove(152.0, 160.0), Gesture.DragEnd), upAt(500, 0, 152.0, 160.0))
    }

    @Test
    fun `a long press released without moving is a click`() {
        down(0, 0, 100.0, 100.0)
        gestures.onTime(100)
        assertEquals(listOf(Gesture.DragStart(100.0, 100.0, 1)), gestures.onTime(400))
        assertEquals(listOf(Gesture.DragEnd), up(600, 0))
    }

    @Test
    fun `a pan never becomes a long press`() {
        down(0, 0, 100.0, 100.0)
        move(50, 0 to Point(150.0, 100.0))
        gestures.onTime(100)
        assertTrue(gestures.onTime(500).isEmpty())
        assertEquals(listOf(Gesture.Pan(10.0, 0.0)), move(600, 0 to Point(160.0, 100.0)))
    }

    @Test
    fun `a long press after a tap drags with the next count, as a double click and drag selects words`() {
        tap(0, 100.0, 100.0)
        down(150, 0, 110.0, 100.0)
        assertEquals(listOf(Gesture.DragStart(100.0, 100.0, 2)), gestures.onTime(550))
        up(600, 0)
        assertEquals(listOf(Gesture.Click(100.0, 100.0, PointerButton.LEFT, 1)), remote(tap(700, 100.0, 100.0)))
    }

    @Test
    fun `a tap held past the long press without its timer still clicks`() {
        down(0, 0, 100.0, 100.0)
        assertEquals(listOf(Gesture.Click(100.0, 100.0, PointerButton.LEFT, 1)), up(700, 0))
    }

    // Two fingers.

    @Test
    fun `a two-finger tap right-clicks between where the fingers came down`() {
        down(0, 0, 100.0, 100.0)
        assertTrue(down(30, 1, 200.0, 300.0).isEmpty())
        assertTrue(up(120, 1).isEmpty())
        assertEquals(listOf(Gesture.Click(150.0, 200.0, PointerButton.RIGHT, 1)), up(150, 0))
    }

    @Test
    fun `a two-finger tap held past the long press clicks nothing`() {
        down(0, 0, 100.0, 100.0)
        down(30, 1, 200.0, 300.0)
        gestures.onTime(130)
        assertNull(gestures.deadline, "two fingers never long-press")
        up(400, 1)
        assertTrue(up(410, 0).isEmpty())
    }

    @Test
    fun `two fingers that moved apart before they lifted do not click`() {
        down(0, 0, 100.0, 100.0)
        down(10, 1, 200.0, 100.0)
        move(40, 0 to Point(100.0, 100.0), 1 to Point(203.0, 100.0))
        up(60, 0)
        move(70, 1 to Point(240.0, 100.0))
        assertTrue(up(90, 1).isEmpty())
    }

    @Test
    fun `two fingers moving together scroll from where they came down`() {
        down(0, 0, 100.0, 100.0)
        down(20, 1, 200.0, 100.0)
        assertTrue(moveAll(60, 0.0, -30.0).isEmpty(), "the window is still open")
        assertEquals(listOf(Gesture.ScrollStart(150.0, 100.0), Gesture.Scroll(0.0, -30.0)), gestures.onTime(120))
        assertEquals(listOf(Gesture.Scroll(2.0, -20.0)), moveAll(140, 2.0, -20.0))
    }

    @Test
    fun `a scroll holds once decided, whatever the fingers do next`() {
        down(0, 0, 100.0, 100.0)
        down(0, 1, 200.0, 100.0)
        assertEquals(listOf(Gesture.ScrollStart(150.0, 100.0), Gesture.Scroll(30.0, 0.0)), moveAll(120, 30.0, 0.0))
        assertTrue(move(140, 0 to Point(80.0, 100.0), 1 to Point(280.0, 100.0)).isEmpty(), "never a zoom")
        assertEquals(listOf(Gesture.Scroll(0.0, 10.0)), moveAll(160, 0.0, 10.0))
    }

    @Test
    fun `a third finger after the scroll is decided changes nothing`() {
        down(0, 0, 100.0, 100.0)
        down(0, 1, 200.0, 100.0)
        moveAll(120, 0.0, 30.0)
        assertTrue(down(130, 2, 300.0, 300.0).isEmpty())
        assertEquals(listOf(Gesture.Scroll(0.0, 10.0)), move(140, 0 to Point(100.0, 140.0), 1 to Point(200.0, 140.0)))
        assertTrue(move(150, 2 to Point(300.0, 100.0)).isEmpty())
    }

    @Test
    fun `a scroll ends when a finger lifts, and the other finger then does nothing`() {
        down(0, 0, 100.0, 100.0)
        down(0, 1, 200.0, 100.0)
        moveAll(120, 0.0, 30.0)
        val ended = up(300, 0)
        assertEquals(listOf(Gesture.ScrollEnd(0.0, 0.0)), ended, "the fingers had stopped")
        assertTrue(moveAll(320, 0.0, 50.0).isEmpty())
        assertTrue(up(340, 1).isEmpty())
    }

    @Test
    fun `a scroll that lifts while moving reports the speed of the fingers`() {
        down(0, 0, 100.0, 100.0)
        down(0, 1, 200.0, 100.0)
        for (time in 110L..200L step 10) moveAll(time, 0.0, 20.0)
        val ended = up(205, 0).single() as Gesture.ScrollEnd
        assertEquals(0.0, ended.velocityX, 1e-6)
        assertEquals(2000.0, ended.velocityY, 1.0)
    }

    @Test
    fun `a quick flick of two fingers within the window scrolls and flings`() {
        down(0, 0, 100.0, 100.0)
        down(5, 1, 200.0, 100.0)
        for (time in 15L..55L step 10) moveAll(time, 0.0, -10.0)
        val lifted = up(57, 1)
        assertEquals(Gesture.ScrollStart(150.0, 100.0), lifted.first())
        val end = lifted.last() as Gesture.ScrollEnd
        assertEquals(-1000.0, end.velocityY, 1.0)
    }

    @Test
    fun `fingers spreading pinch about the point between them, with the way they moved`() {
        down(0, 0, 100.0, 100.0)
        down(0, 1, 200.0, 100.0)
        val pinch = move(120, 0 to Point(60.0, 110.0), 1 to Point(260.0, 110.0))
        assertEquals(listOf(Gesture.Pan(10.0, 10.0), Gesture.Zoom(2.0, 160.0, 110.0)), pinch)
        assertEquals(
            listOf(Gesture.Zoom(250.0 / 200.0, 160.0, 110.0)),
            move(140, 0 to Point(35.0, 110.0), 1 to Point(285.0, 110.0)),
        )
        assertEquals(listOf(Gesture.Settle(160.0, 110.0)), up(160, 0))
        assertEquals(listOf(Gesture.Pan(5.0, 0.0)), move(180, 1 to Point(290.0, 110.0)), "the other finger pans on")
        assertTrue(up(200, 1).isEmpty())
    }

    @Test
    fun `a pinch holds once decided, even as the fingers move together`() {
        down(0, 0, 100.0, 100.0)
        down(0, 1, 200.0, 100.0)
        move(120, 0 to Point(80.0, 100.0), 1 to Point(220.0, 100.0))
        assertEquals(listOf(Gesture.Pan(0.0, 50.0)), moveAll(140, 0.0, 50.0))
    }

    @Test
    fun `one finger pinches near where the other stays`() {
        down(0, 0, 100.0, 100.0)
        down(0, 1, 200.0, 100.0)
        val pinch = move(120, 1 to Point(240.0, 100.0))
        assertTrue(pinch.any { it is Gesture.Zoom }, "the span changed twice as much as the centre moved")
    }

    @Test
    fun `a second finger on a pan pinches, and the pan goes on without a jump`() {
        down(0, 0, 100.0, 100.0)
        move(20, 0 to Point(140.0, 100.0))
        gestures.onTime(100)
        assertTrue(down(200, 1, 240.0, 100.0).isEmpty())
        assertEquals(
            listOf(Gesture.Zoom(2.0, 190.0, 100.0)),
            move(220, 0 to Point(90.0, 100.0), 1 to Point(290.0, 100.0)),
        )
    }

    @Test
    fun `the window starts again with each finger that comes down`() {
        down(0, 0, 100.0, 100.0)
        gestures.onTime(100)
        down(150, 1, 200.0, 100.0)
        assertEquals(250L, gestures.deadline)
        moveAll(200, 0.0, 30.0)
        assertTrue(gestures.onTime(249).isEmpty())
        assertEquals(listOf(Gesture.ScrollStart(150.0, 100.0), Gesture.Scroll(0.0, 30.0)), gestures.onTime(250))
    }

    @Test
    fun `a finger lifted from an undecided pair leaves the other one nothing to do`() {
        down(0, 0, 100.0, 100.0)
        down(0, 1, 200.0, 100.0)
        up(50, 1)
        assertTrue(move(80, 0 to Point(160.0, 100.0)).isEmpty())
        assertTrue(gestures.onTime(500).isEmpty())
        assertTrue(up(600, 0).isEmpty())
    }

    // Three fingers.

    @ParameterizedTest
    @CsvSource("0, -60, UP", "-60, 0, LEFT", "60, 0, RIGHT")
    fun `three fingers swipe once their direction is clear`(dx: Double, dy: Double, direction: SwipeDirection) {
        down(0, 0, 100.0, 300.0)
        down(10, 1, 200.0, 300.0)
        down(20, 2, 300.0, 300.0)
        assertTrue(moveAll(40, dx / 2, dy / 2).isEmpty(), "not far enough yet")
        assertEquals(listOf(Gesture.Swipe(direction)), moveAll(60, dx / 2, dy / 2))
        assertTrue(moveAll(80, dx, dy).isEmpty(), "once")
        up(100, 0)
        up(100, 1)
        assertTrue(up(100, 2).isEmpty())
    }

    @Test
    fun `three fingers swiping down do nothing`() {
        down(0, 0, 100.0, 300.0)
        down(0, 1, 200.0, 300.0)
        down(0, 2, 300.0, 300.0)
        assertTrue(moveAll(40, 0.0, 200.0).isEmpty())
        assertTrue(moveAll(60, -200.0, 0.0).isEmpty(), "decided")
    }

    @Test
    fun `a diagonal swipe waits for its direction to be clear`() {
        down(0, 0, 100.0, 300.0)
        down(0, 1, 200.0, 300.0)
        down(0, 2, 300.0, 300.0)
        assertTrue(moveAll(40, -60.0, -40.0).isEmpty())
        assertEquals(listOf(Gesture.Swipe(SwipeDirection.LEFT)), moveAll(60, -60.0, 0.0))
    }

    @Test
    fun `a short swipe goes by its direction when a finger lifts`() {
        down(0, 0, 100.0, 300.0)
        down(0, 1, 200.0, 300.0)
        down(0, 2, 300.0, 300.0)
        moveAll(40, 0.0, -20.0)
        assertEquals(listOf(Gesture.Swipe(SwipeDirection.UP)), up(60, 1))
    }

    @Test
    fun `three fingers that hardly moved do nothing`() {
        down(0, 0, 100.0, 300.0)
        down(0, 1, 200.0, 300.0)
        down(0, 2, 300.0, 300.0)
        moveAll(40, 6.0, -6.0)
        assertTrue(up(60, 1).isEmpty())
        assertTrue(up(70, 0).isEmpty())
        assertTrue(up(80, 2).isEmpty(), "no tap either")
    }

    @Test
    fun `a third finger that lands before two fingers are decided makes a three-finger swipe`() {
        down(0, 0, 100.0, 300.0)
        down(10, 1, 200.0, 300.0)
        moveAll(30, 0.0, -5.0)
        down(40, 2, 300.0, 295.0)
        assertEquals(listOf(Gesture.Swipe(SwipeDirection.UP)), moveAll(60, 0.0, -60.0))
    }

    // The system taking the touch.

    @Test
    fun `a cancelled tap clicks nothing, then or later`() {
        down(0, 0, 100.0, 100.0)
        assertTrue(cancel(50).isEmpty())
        assertNull(gestures.deadline)
        assertTrue(gestures.onTime(500).isEmpty())
        assertEquals(listOf(Gesture.Click(100.0, 100.0, PointerButton.LEFT, 1)), remote(tap(100, 100.0, 100.0)))
    }

    @Test
    fun `a cancelled pan or pinch puts the picture back`() {
        down(0, 0, 100.0, 100.0)
        move(20, 0 to Point(150.0, 100.0))
        gestures.onTime(100)
        assertEquals(listOf(Gesture.Restore), cancel(120))

        down(200, 0, 100.0, 100.0)
        down(200, 1, 200.0, 100.0)
        move(320, 0 to Point(50.0, 100.0), 1 to Point(250.0, 100.0))
        assertEquals(listOf(Gesture.Restore), cancel(340))
    }

    @Test
    fun `a cancelled scroll is cancelled and a cancelled drag releases`() {
        down(0, 0, 100.0, 100.0)
        down(0, 1, 200.0, 100.0)
        moveAll(120, 0.0, 30.0)
        assertEquals(listOf(Gesture.ScrollCancel), cancel(140))

        down(200, 0, 100.0, 100.0)
        gestures.onTime(600)
        assertEquals(listOf(Gesture.DragEnd), cancel(700))
    }

    @Test
    fun `a cancelled swipe does nothing`() {
        down(0, 0, 100.0, 300.0)
        down(0, 1, 200.0, 300.0)
        down(0, 2, 300.0, 300.0)
        moveAll(40, 0.0, 20.0)
        assertTrue(cancel(60).isEmpty())
    }

    @Test
    fun `a swipe from an edge the system swipes from never pans, but taps and long presses still work`() {
        gestures.ownArea = ViewRect(50.0, 50.0, 950.0, 1950.0)
        down(0, 0, 10.0, 500.0)
        move(30, 0 to Point(200.0, 500.0))
        assertTrue(gestures.onTime(100).isEmpty())
        assertTrue(move(130, 0 to Point(300.0, 500.0)).isEmpty())
        assertTrue(up(150, 0).isEmpty())

        assertEquals(listOf(Gesture.Click(990.0, 500.0, PointerButton.LEFT, 1)), remote(tap(500, 990.0, 500.0)))
        down(1000, 0, 500.0, 1990.0)
        assertEquals(listOf(Gesture.DragStart(500.0, 1990.0, 1)), gestures.onTime(1400))
        up(1500, 0)

        down(2000, 0, 500.0, 500.0)
        move(2030, 0 to Point(560.0, 500.0))
        assertEquals(listOf(Gesture.Pan(60.0, 0.0)), gestures.onTime(2100), "inside, it pans")
        up(2150, 0)

        down(3000, 0, 10.0, 500.0)
        down(3010, 1, 200.0, 500.0)
        assertEquals(
            listOf(Gesture.ScrollStart(105.0, 500.0), Gesture.Scroll(0.0, 30.0)),
            moveAll(3120, 0.0, 30.0),
            "two fingers are not the system's",
        )
    }

    @Test
    fun `a cancel breaks the row of taps`() {
        tap(0, 100.0, 100.0)
        down(100, 0, 100.0, 100.0)
        cancel(120)
        assertEquals(listOf(Gesture.Click(100.0, 100.0, PointerButton.LEFT, 1)), remote(tap(200, 100.0, 100.0)))
    }

    @Test
    fun `a first finger down while the last touch never ended ends it first`() {
        down(0, 0, 100.0, 100.0)
        gestures.onTime(400)
        fingers.clear()
        assertEquals(listOf(Gesture.DragEnd, Gesture.Touched), down(1000, 1, 300.0, 300.0), "a lost lift")
        assertEquals(listOf(Gesture.Click(300.0, 300.0, PointerButton.LEFT, 1)), up(1060, 1))

        down(2000, 0, 100.0, 100.0)
        down(2000, 1, 200.0, 100.0)
        moveAll(2120, 0.0, 30.0)
        fingers.clear()
        assertEquals(listOf(Gesture.ScrollCancel, Gesture.Touched), down(3000, 2, 300.0, 300.0))
        fingers.clear()

        down(4000, 0, 100.0, 100.0)
        move(4020, 0 to Point(150.0, 100.0))
        gestures.onTime(4100)
        fingers.clear()
        assertEquals(listOf(Gesture.Touched), down(5000, 1, 300.0, 300.0), "the picture stays where it was panned")
        fingers.clear()

        down(6000, 0, 100.0, 100.0)
        down(6000, 1, 200.0, 100.0)
        move(6120, 0 to Point(50.0, 100.0), 1 to Point(250.0, 100.0))
        fingers.clear()
        assertEquals(listOf(Gesture.Settle(150.0, 100.0), Gesture.Touched), down(7000, 2, 300.0, 300.0))
    }

    @Test
    fun `every touch begins by saying so, once`() {
        assertEquals(listOf(Gesture.Touched), down(0, 0, 100.0, 100.0))
        assertTrue(down(10, 1, 200.0, 100.0).none { it == Gesture.Touched })
        up(20, 0)
        up(30, 1)
        assertEquals(listOf(Gesture.Touched), down(1000, 0, 100.0, 100.0))
    }

    @Test
    fun `moves and lifts of fingers the gesture never saw are ignored`() {
        assertTrue(move(0, 5 to Point(10.0, 10.0)).isEmpty())
        assertTrue(gestures.onEvent(TouchEvent(TouchEvent.Kind.UP, 10, emptyList(), 5)).isEmpty())
        assertNull(gestures.deadline)
    }

    // The speed at the lift.

    @Test
    fun `fingers that stopped before they lifted fling nothing`() {
        val estimate = VelocityEstimate()
        for (time in 0L..100L step 10) estimate.add(time, Point(time.toDouble(), 0.0))
        assertEquals(1000.0, estimate.at(110).x, 1e-6)
        assertEquals(Point(0.0, 0.0), estimate.at(141))
    }

    @Test
    fun `only the last 100 ms count`() {
        val estimate = VelocityEstimate()
        for (time in 0L..100L step 10) estimate.add(time, Point(0.0, 0.0))
        for (time in 110L..300L step 10) estimate.add(time, Point(0.0, (time - 100) * 2.0))
        assertEquals(2000.0, estimate.at(300).y, 1e-6)
    }

    @Test
    fun `a single sample or samples at one time fling nothing`() {
        val estimate = VelocityEstimate()
        estimate.add(0, Point(0.0, 0.0))
        assertEquals(Point(0.0, 0.0), estimate.at(0))
        estimate.add(0, Point(50.0, 0.0))
        assertEquals(Point(0.0, 0.0), estimate.at(0))
    }

    @Test
    fun `a slow scroll flings nothing and a fast one no faster than the limit`() {
        down(0, 0, 100.0, 100.0)
        down(0, 1, 200.0, 100.0)
        moveAll(110, 0.0, 20.0)
        for (time in 120L..200L step 10) moveAll(time, 0.0, 0.4)
        assertEquals(listOf(Gesture.ScrollEnd(0.0, 0.0)), up(201, 0), "40 px/s is below the minimum")
        up(202, 1)

        down(300, 0, 100.0, 100.0)
        down(300, 1, 200.0, 100.0)
        for (time in 410L..500L step 10) moveAll(time, 300.0, 400.0)
        val fast = up(501, 0).single() as Gesture.ScrollEnd
        assertEquals(CONFIG.maxFlingVelocity, hypot(fast.velocityX, fast.velocityY), 1e-6)
        assertEquals(0.75, fast.velocityX / fast.velocityY, 1e-9)
    }

    private fun upAt(time: Long, id: Int, x: Double, y: Double): List<Gesture> {
        fingers[id] = TouchPointer(id, x, y)
        return up(time, id)
    }

    private companion object {
        val CONFIG = GestureConfig(
            touchSlop = 10.0,
            longPressTimeout = 400,
            doubleTapTimeout = 300,
            swipeDistance = 50.0,
            minFlingVelocity = 50.0,
            maxFlingVelocity = 8000.0,
        )
    }
}
