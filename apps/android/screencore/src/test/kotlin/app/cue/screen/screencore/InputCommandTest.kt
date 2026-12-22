package app.cue.screen.screencore

import app.cue.screen.screencore.InputCommand.Click
import app.cue.screen.screencore.InputCommand.Key
import app.cue.screen.screencore.InputCommand.Move
import app.cue.screen.screencore.InputCommand.Scroll
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class InputCommandTest {

    @Test
    fun `a move gives way to the next one and to nothing else`() {
        assertEquals(Move(3, 4, 1), Move(1, 2, 1).merged(Move(3, 4, 1)))
        assertNull(Move(1, 2, 0).merged(Click(1, 2, 1, 1)))
        assertNull(Click(1, 2, 1, 1).merged(Move(3, 4, 1)))
        assertNull(Move(1, 2, 0).merged(Key(Keysym.UP, true)))
    }

    @Test
    fun `the scrolls of one stretch add up, the first and last of each go alone`() {
        val changed = Scroll(1, 2, 5, 6, CueGesturePhase.CHANGED, CueMomentumPhase.NONE, gesture = true)
        assertEquals(changed.copy(dx = 4, dy = 6), changed.merged(changed.copy(dx = 3, dy = 4)))
        val coasting = Scroll(0, 2, 5, 6, CueGesturePhase.NONE, CueMomentumPhase.CHANGED, gesture = false)
        assertEquals(coasting.copy(dy = 5), coasting.merged(coasting.copy(dy = 3)))

        val began = changed.copy(phase = CueGesturePhase.BEGAN)
        assertNull(began.merged(changed), "the first goes alone")
        assertNull(changed.merged(changed.copy(phase = CueGesturePhase.ENDED)), "and so does the last")
        assertNull(changed.merged(coasting))
        assertNull(changed.merged(changed.copy(gesture = false)))
        assertNull(changed.merged(changed.copy(buttons = 1)))
        assertNull(coasting.merged(coasting.copy(momentum = CueMomentumPhase.ENDED)))
        assertNull(changed.merged(Move(0, 0, 0)))
    }

    @Test
    fun `a sum never overflows`() {
        val big = Scroll(Int.MAX_VALUE, Int.MIN_VALUE, 0, 0, CueGesturePhase.CHANGED, CueMomentumPhase.NONE, true)
        assertEquals(big, big.merged(big.copy(dx = 5, dy = -5)))
    }

    @Test
    fun `wheel bits are a press and release a line, up or down, at most ten, and none with a button held`() {
        assertEquals(listOf(WheelBits.UP, 0, WheelBits.UP, 0), WheelBits().masks(dy = 25, buttons = 0))
        assertEquals(listOf(WheelBits.DOWN, 0), WheelBits().masks(dy = -10, buttons = 0))
        assertEquals(20, WheelBits().masks(dy = 1000, buttons = 0).size)
        assertTrue(WheelBits().masks(dy = 9, buttons = 0).isEmpty(), "less than a line")
        assertTrue(WheelBits().masks(dy = 30, buttons = CueButton.LEFT).isEmpty())
    }

    @Test
    fun `what is short of a line is carried over to the next scroll the same way`() {
        val wheel = WheelBits()
        assertTrue(wheel.masks(dy = 6, buttons = 0).isEmpty())
        assertEquals(listOf(WheelBits.UP, 0), wheel.masks(dy = 6, buttons = 0), "12 points")
        assertEquals(listOf(WheelBits.UP, 0), wheel.masks(dy = 8, buttons = 0), "the 2 left over and 8")
        wheel.masks(dy = 7, buttons = 0)
        assertTrue(wheel.masks(dy = -7, buttons = 0).isEmpty(), "the other way starts afresh")
        assertEquals(listOf(WheelBits.DOWN, 0), wheel.masks(dy = -3, buttons = 0))
        wheel.masks(dy = 7, buttons = 0)
        wheel.masks(dy = 0, buttons = 0)
        assertTrue(wheel.masks(dy = 7, buttons = 0).isEmpty(), "the end of a gesture starts afresh")
        assertTrue(wheel.masks(dy = 7, buttons = CueButton.LEFT).isEmpty())
        assertTrue(wheel.masks(dy = 7, buttons = 0).isEmpty(), "so does a button held")
    }
}
