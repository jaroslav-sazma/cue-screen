package app.cue.screen.screencore

import kotlin.math.abs
import kotlin.math.min
import kotlin.math.sign

// A point of the Mac's framebuffer, in its pixels, as the Mac reads a pointer's position.
data class FramebufferPoint(val x: Int, val y: Int)

// One call into the core, in the order the session sends them. Positions are framebuffer pixels.
sealed interface InputCommand {

    data class Move(val x: Int, val y: Int, val buttons: Int) : InputCommand

    // A press or a release: `buttons` is the mask after it, `clicks` the press's count.
    data class Click(val x: Int, val y: Int, val buttons: Int, val clicks: Int) : InputCommand

    // `dx`, `dy` in the Mac's points, up and left positive, following the fingers as natural
    // scrolling does; `phase` a CueGesturePhase, `momentum` a CueMomentumPhase. Inside a trackpad's
    // gesture, `gesture`, a gesture scroll of the same distance goes before it, which AppKit's
    // swipe between pages follows. `buttons` are those held meanwhile.
    @Suppress("LongParameterList")
    data class Scroll(
        val dx: Int,
        val dy: Int,
        val x: Int,
        val y: Int,
        val phase: Int,
        val momentum: Int,
        val gesture: Boolean,
        val buttons: Int = 0,
    ) : InputCommand

    // The start or the end of a scroll's gesture series.
    data class Series(val begin: Boolean, val x: Int, val y: Int) : InputCommand

    data class Key(val keysym: Int, val down: Boolean) : InputCommand
}

// While the input thread lags, a move not yet sent gives way to the next one, and scrolls of one
// stretch of a gesture go as their sum; the first and last of each stretch, which carry its
// phases, and everything else go as they are, in order.
fun InputCommand.merged(next: InputCommand): InputCommand? = when {
    this is InputCommand.Move && next is InputCommand.Move -> next
    this is InputCommand.Scroll && next is InputCommand.Scroll && sameStretch(next) ->
        next.copy(dx = addClamped(dx, next.dx), dy = addClamped(dy, next.dy))
    else -> null
}

private fun InputCommand.Scroll.sameStretch(next: InputCommand.Scroll): Boolean {
    val changing = (phase == CueGesturePhase.CHANGED && momentum == CueMomentumPhase.NONE) ||
        (phase == CueGesturePhase.NONE && momentum == CueMomentumPhase.CHANGED)
    return changing && phase == next.phase && momentum == next.momentum && gesture == next.gesture &&
        buttons == next.buttons
}

private fun addClamped(a: Int, b: Int): Int =
    (a.toLong() + b).coerceIn(Int.MIN_VALUE.toLong(), Int.MAX_VALUE.toLong()).toInt()

// Without Apple's scroll message a scroll goes as the wheel bits of pointer events: a press and
// release of 0x08 up or 0x10 down for each line of ten points, at most ten a scroll, which a Mac
// scrolls by a little only, and only vertically. A positive `dy`, the fingers going down, turns
// the wheel up, which brings what lies above into view, as the fingers do with natural scrolling.
// What is short of a line is carried over to the next scroll; a scroll of nothing, as at the end
// of a gesture, one the other way and one while a button is held, which sends none since the masks
// would release the button, start afresh.
class WheelBits {
    private var carry = 0

    fun masks(dy: Int, buttons: Int): List<Int> {
        if (buttons != 0 || dy == 0) {
            carry = 0
            return emptyList()
        }
        if (carry.sign * dy.sign < 0) carry = 0
        val total = carry.toLong() + dy
        val lines = total / POINTS_PER_LINE
        carry = (total - lines * POINTS_PER_LINE).toInt()
        val bit = if (lines > 0) UP else DOWN
        return List(min(abs(lines), MAX_LINES).toInt()) { listOf(bit, 0) }.flatten()
    }

    companion object {
        const val UP = 0x08
        const val DOWN = 0x10
        private const val POINTS_PER_LINE = 10
        private const val MAX_LINES = 10L
    }
}
