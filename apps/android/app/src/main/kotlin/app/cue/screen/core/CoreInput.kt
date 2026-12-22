package app.cue.screen.core

import app.cue.screen.screencore.CueGestureSeries
import app.cue.screen.screencore.CueResult
import app.cue.screen.screencore.InputCommand
import app.cue.screen.screencore.WheelBits

// The calls into the core for one command, with what a Mac that does not accept a message gets
// instead, as the macOS client does it. Every scroll follows the fingers, as natural scrolling
// does, and says so. `wheel` carries the wheel bits' remainder from one scroll of the client to
// the next.
object CoreInput {

    fun send(client: CoreClient, command: InputCommand, wheel: WheelBits): Int = when (command) {
        is InputCommand.Move -> client.pointer(command.x, command.y, command.buttons)
        is InputCommand.Click -> click(client, command)
        is InputCommand.Scroll -> scroll(client, command, wheel)
        is InputCommand.Series -> client.gestureSeries(command.begin, CueGestureSeries.SCROLL, command.x, command.y)
        is InputCommand.Key -> client.key(command.keysym, command.down)
    }

    // Without Apple's click message a press goes as a plain pointer event, and the Mac chains
    // clicks by its own double-click interval.
    private fun click(client: CoreClient, click: InputCommand.Click): Int {
        val result = client.click(click.x, click.y, click.buttons, click.clicks)
        if (result != CueResult.UNSUPPORTED) return result
        return client.pointer(click.x, click.y, click.buttons)
    }

    // Mask 0 for the gesture scroll, as the macOS client sends it.
    private fun scroll(client: CoreClient, scroll: InputCommand.Scroll, wheel: WheelBits): Int {
        if (scroll.gesture) {
            client.gestureScroll(
                scroll.dx.toFloat(),
                scroll.dy.toFloat(),
                true,
                scroll.phase,
                0,
                scroll.x,
                scroll.y,
            )
        }
        val result = client.scroll(scroll.dx, scroll.dy, scroll.x, scroll.y, scroll.phase, scroll.momentum, true)
        return if (result == CueResult.UNSUPPORTED) wheel(client, scroll, wheel) else result
    }

    private fun wheel(client: CoreClient, scroll: InputCommand.Scroll, wheel: WheelBits): Int {
        for (mask in wheel.masks(scroll.dy, scroll.buttons)) {
            val sent = client.pointer(scroll.x, scroll.y, mask)
            if (sent != CueResult.OK) return sent
        }
        return CueResult.OK
    }
}
