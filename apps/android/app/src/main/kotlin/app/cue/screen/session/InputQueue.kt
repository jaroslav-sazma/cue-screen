package app.cue.screen.session

import android.os.Process
import android.util.Log
import app.cue.screen.core.CoreClient
import app.cue.screen.core.CoreInput
import app.cue.screen.screencore.CueResult
import app.cue.screen.screencore.InputCommand
import app.cue.screen.screencore.WheelBits
import app.cue.screen.screencore.merged
import java.util.concurrent.Executor
import java.util.concurrent.Executors

// The session's input, sent off the main thread, since a call into the core writes to the Mac
// and waits while it does not read, in the order it came, one call at a time on `executor`. What
// has not been sent yet merges with what follows, as InputCommand.merged allows: never across a
// command of another kind, so a move is never reordered against a press or a release. Each
// command goes to the client it was queued for, so that nothing of a session that ended reaches
// the next.
class InputQueue(private val executor: Executor = Executors.newSingleThreadExecutor(::inputThread)) {

    private class Queued(val client: CoreClient, val command: InputCommand)

    private val lock = Any()
    private val pending = ArrayDeque<Queued>()
    private var draining = false

    // Only `drain` touches these, one call at a time.
    private var wheelClient: CoreClient? = null
    private var wheel = WheelBits()

    fun send(client: CoreClient, commands: List<InputCommand>) {
        if (commands.isEmpty()) return
        val start = synchronized(lock) {
            for (command in commands) {
                val tail = pending.lastOrNull()
                val merged = tail?.takeIf { it.client === client }?.command?.merged(command)
                if (merged != null) {
                    pending[pending.lastIndex] = Queued(client, merged)
                } else {
                    pending.addLast(Queued(client, command))
                }
            }
            !draining.also { draining = true }
        }
        if (start) executor.execute(::drain)
    }

    // A call that throws leaves the rest for the next send rather than stopping the queue for good.
    private fun drain() {
        var done = false
        try {
            while (true) {
                val next = synchronized(lock) {
                    pending.removeFirstOrNull().also { if (it == null) draining = false }
                } ?: break
                if (next.client !== wheelClient) {
                    wheelClient = next.client
                    wheel = WheelBits()
                }
                val result = CoreInput.send(next.client, next.command, wheel)
                if (result != CueResult.OK && result != CueResult.NOT_CONNECTED) {
                    Log.d(TAG, "The core did not send ${next.command::class.simpleName}: $result")
                }
            }
            done = true
        } finally {
            if (!done) synchronized(lock) { draining = false }
        }
    }

    private companion object {
        const val TAG = "CueScreen"
    }
}

// The input goes out as promptly as the picture comes in.
private fun inputThread(task: Runnable): Thread = Thread(
    {
        Process.setThreadPriority(Process.THREAD_PRIORITY_DISPLAY)
        task.run()
    },
    "CueInput",
).apply { isDaemon = true }
