package app.cue.screen.core

import androidx.test.ext.junit.runners.AndroidJUnit4
import app.cue.screen.screencore.CueAbi
import app.cue.screen.screencore.CueDisplaySelection
import app.cue.screen.screencore.CueEnd
import app.cue.screen.screencore.CueGesturePhase
import app.cue.screen.screencore.CueKeyVerdict
import app.cue.screen.screencore.CueMomentumPhase
import app.cue.screen.screencore.CueQuality
import app.cue.screen.screencore.CueResult
import app.cue.screen.screencore.CueSession
import app.cue.screen.screencore.CueState
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

// The core through its JVM interface, on the device: against no Mac, a closed port and a fake Mac
// on loopback that answers only the start of the login.
@RunWith(AndroidJUnit4::class)
class CueCoreTest {

    private val loopback = InetAddress.getLoopbackAddress()
    private var liveBefore = 0

    @Before
    fun countClients() {
        liveBefore = CueClient.liveClients
    }

    @After
    fun nothingLeaks() {
        waitUntil("every client ends and frees its memory") { CueClient.liveClients == liveBefore }
    }

    @Test
    fun theLibraryLoadsAndSpeaksTheHeadersVersion() {
        assertEquals(CueAbi.VERSION, CueClient.abiVersion)
    }

    @Test
    fun aConfigurationTheCoreRefusesStartsNothingAndTheCoreWipesThePassword() {
        val password = "secret".toByteArray()
        val raw = password.copyOf()
        val handle = CueCore.create(
            "mac.local", 0, "alice", raw, CueSession.OWN, CueQuality.ADAPTIVE,
            CueDisplaySelection.MAIN, 0, null, Recorder(),
        )
        assertEquals(0L, handle)
        assertArrayEquals(ByteArray(password.size), raw)
        assertNull(CueClient.connect(config(port = 5900, pinnedKey = ByteArray(3)), password, Recorder()))
        assertArrayEquals(ByteArray(password.size), password)
    }

    @Test
    fun aClosedPortEndsAsUnreachable() {
        val port = ServerSocket(0, 1, loopback).use { it.localPort }
        val recorder = Recorder()
        val client = CueClient.connect(config(port), "secret".toByteArray(), recorder)!!
        val (code, message) = recorder.ended()
        assertEquals(message, CueEnd.UNREACHABLE, code)
        assertEquals(listOf("state ${CueState.CONNECTING}"), recorder.events.filter { it.startsWith("state") })
        assertEquals(CueResult.NOT_CONNECTED, client.pause())
        client.close()
        assertEquals(CueResult.NOT_CONNECTED, client.resume())
    }

    // The library registers its methods with their signatures as it loads, so that loading it
    // proves they match; each call here proves the arguments arrive where the core reads them.
    @Test
    fun everyNativeMethodAnswersTheHandleZero() {
        val invalid = CueResult.INVALID_ARGUMENT
        assertEquals(invalid, CueCore.trustKey(0, true))
        assertEquals(invalid, CueCore.pause(0))
        assertEquals(invalid, CueCore.resume(0))
        assertEquals(invalid, CueCore.selectDisplay(0, CueDisplaySelection.MAIN, 0))
        assertEquals(invalid, CueCore.setQuality(0, CueQuality.ADAPTIVE))
        assertEquals(invalid, CueCore.refresh(0))
        assertEquals(invalid, CueCore.key(0, KEYSYM_A, true))
        assertEquals(invalid, CueCore.pointer(0, 1, 2, 0))
        assertEquals(invalid, CueCore.click(0, 1, 2, 1, 1))
        assertEquals(invalid, CueCore.scroll(0, 0, 1, 1, 2, CueGesturePhase.NONE, CueMomentumPhase.NONE, false))
        assertEquals(invalid, CueCore.gestureSeries(0, true, 1, 1, 2))
        assertEquals(invalid, CueCore.gestureScroll(0, 0f, 1f, false, CueGesturePhase.NONE, 0, 1, 2))
        assertNull(CueCore.lockFrame(0, LongArray(CueCore.FRAME_INFO_LEN), IntArray(CueCore.RECT_FIELDS)))
        CueCore.unlockFrame(0)
        CueCore.disconnect(0)
        CueCore.free(0)
    }

    @Test
    fun anEndedSessionAnswersEveryCallAsNotConnectedAndChecksItsArguments() {
        val port = ServerSocket(0, 1, loopback).use { it.localPort }
        val recorder = Recorder()
        val handle = CueCore.create(
            loopback.hostAddress!!, port, "alice", "secret".toByteArray(), CueSession.OWN, CueQuality.ADAPTIVE,
            CueDisplaySelection.MAIN, 0, null, recorder,
        )
        assertTrue(handle != 0L)
        try {
            assertEquals(CueEnd.UNREACHABLE, recorder.ended().first)
            val gone = CueResult.NOT_CONNECTED
            assertEquals(gone, CueCore.trustKey(handle, true))
            assertEquals(gone, CueCore.pause(handle))
            assertEquals(gone, CueCore.resume(handle))
            assertEquals(gone, CueCore.selectDisplay(handle, CueDisplaySelection.ONE, 7))
            assertEquals(gone, CueCore.setQuality(handle, CueQuality.FULL))
            assertEquals(gone, CueCore.refresh(handle))
            assertEquals(gone, CueCore.key(handle, KEYSYM_A, false))
            assertEquals(gone, CueCore.pointer(handle, 1, 2, 1))
            assertEquals(gone, CueCore.click(handle, 1, 2, 1, 2))
            assertEquals(gone, CueCore.scroll(handle, -3, 4, 1, 2, CueGesturePhase.ENDED, CueMomentumPhase.NONE, true))
            assertEquals(gone, CueCore.gestureSeries(handle, false, 1, 1, 2))
            assertEquals(gone, CueCore.gestureScroll(handle, 0.5f, -1f, true, CueGesturePhase.BEGAN, 0, 1, 2))

            val invalid = CueResult.INVALID_ARGUMENT
            assertEquals(invalid, CueCore.selectDisplay(handle, UNKNOWN, 0))
            assertEquals(invalid, CueCore.setQuality(handle, UNKNOWN))
            assertEquals(invalid, CueCore.pointer(handle, -1, 2, 0))
            assertEquals(invalid, CueCore.pointer(handle, 1, 2, BUTTONS_OUT_OF_RANGE))
            assertEquals(invalid, CueCore.click(handle, 1, 2, 1, TOO_MANY_CLICKS))
            assertEquals(invalid, CueCore.scroll(handle, 0, 0, 1, 2, UNKNOWN, CueMomentumPhase.NONE, false))
            assertEquals(invalid, CueCore.scroll(handle, 0, 0, 1, 2, CueGesturePhase.NONE, UNKNOWN, false))
            assertEquals(invalid, CueCore.gestureSeries(handle, true, 1, 1, -2))
            assertEquals(invalid, CueCore.gestureScroll(handle, 0f, 0f, false, UNKNOWN, 0, 1, 2))

            assertNull(CueCore.lockFrame(handle, LongArray(CueCore.FRAME_INFO_LEN), IntArray(CueCore.RECT_FIELDS)))
            CueCore.unlockFrame(handle)
            CueCore.disconnect(handle)
        } finally {
            CueCore.free(handle)
        }
    }

    @Test
    fun aListenerThatThrowsDoesNotStopTheSessionFromEnding() {
        val port = ServerSocket(0, 1, loopback).use { it.localPort }
        val recorder = Recorder(throwAfterEnd = true) { throw IllegalStateException("the listener fails: $it") }
        val client = CueClient.connect(config(port), "secret".toByteArray(), recorder)!!
        val (code, message) = recorder.ended()
        assertEquals(message, CueEnd.UNREACHABLE, code)
        assertTrue(recorder.events.toString(), recorder.events.any { it.startsWith("state") })
        client.close()
        assertEquals(CueResult.NOT_CONNECTED, client.pause())
    }

    @Test
    fun theMacsRefusalEndsTheSessionWithItsCode() {
        FakeMac().use { mac ->
            val recorder = Recorder()
            val client = CueClient.connect(config(mac.port), "secret".toByteArray(), recorder)!!
            mac.answer { input, output ->
                output.write("RFB 003.889\n".toByteArray())
                assertEquals("RFB 003.889\n", String(input.readNBytes(12)))
                val reason = "no thanks".toByteArray()
                output.write(byteArrayOf(0, 0, 0, 0, reason.size.toByte()) + reason)
            }
            val (code, message) = recorder.ended()
            assertEquals(message, CueEnd.SERVER_REFUSED, code)
            assertTrue(message, "no thanks" in message)
            assertEquals(
                listOf("state ${CueState.CONNECTING}", "state ${CueState.LOGGING_IN}"),
                recorder.events.filter { it.startsWith("state") },
            )
            client.close()
        }
    }

    @Test
    fun noCallbackComesAfterTheClientIsClosed() {
        FakeMac().use { mac ->
            val loggingIn = CountDownLatch(1)
            val recorder = Recorder { if (it == "state ${CueState.LOGGING_IN}") loggingIn.countDown() }
            val client = CueClient.connect(config(mac.port), "secret".toByteArray(), recorder)!!
            val silent = CountDownLatch(1)
            mac.answer { _, output ->
                output.write("RFB 003.889\n".toByteArray())
                silent.await(WAIT_SECONDS, TimeUnit.SECONDS)
            }
            assertTrue("the login starts", loggingIn.await(WAIT_SECONDS, TimeUnit.SECONDS))
            assertNull("no picture yet", client.withFrame(IntArray(4)) { it })
            client.close()
            val after = recorder.events.size
            Thread.sleep(QUIET_MILLIS)
            assertEquals(recorder.events.toString(), after, recorder.events.size)
            assertTrue(recorder.events.none { it.startsWith("ended") })
            assertEquals(CueResult.NOT_CONNECTED, client.trustKey(true))
            assertNull(client.withFrame(IntArray(4)) { it })
            silent.countDown()
        }
    }

    private fun config(port: Int, pinnedKey: ByteArray? = null) = ConnectConfig(
        host = loopback.hostAddress!!,
        port = port,
        user = "alice",
        session = CueSession.OWN,
        quality = CueQuality.ADAPTIVE,
        pinnedKey = pinnedKey,
    )

    // `onEvent` runs after each event is recorded, and for the end, once it is known, only with
    // `throwAfterEnd`.
    private class Recorder(
        private val throwAfterEnd: Boolean = false,
        private val onEvent: (String) -> Unit = {},
    ) : CueListener {
        val events = CopyOnWriteArrayList<String>()
        private val end = CountDownLatch(1)
        @Volatile private var ending: Pair<Int, String>? = null

        private fun record(event: String) {
            events += event
            onEvent(event)
        }

        fun ended(): Pair<Int, String> {
            assertTrue("the session ends", end.await(WAIT_SECONDS, TimeUnit.SECONDS))
            return ending!!
        }

        override fun onState(state: Int) = record("state $state")

        override fun onServerKey(key: ByteArray): Int {
            record("key")
            return CueKeyVerdict.REJECT
        }

        override fun onSession(name: String, key: ByteArray, width: Int, height: Int) = record("session")

        override fun onLayout(
            displays: IntArray,
            densities: DoubleArray,
            framebufferWidth: Int,
            framebufferHeight: Int,
            current: Int,
            flags: Int,
        ) = record("layout")

        override fun onFrameReady() = record("frame")

        override fun onCursor(id: Int, bgra: ByteArray, width: Int, height: Int, hotspotX: Int, hotspotY: Int) =
            record("cursor")

        override fun onCursorPosition(x: Int, y: Int) = record("position")

        override fun onStatus(code: Int) = record("status $code")

        override fun onKeyboard(source: String, secureInput: Boolean) = record("keyboard")

        override fun onQuality(quality: Int) = record("quality $quality")

        override fun onBell() = record("bell")

        override fun onEnded(code: Int, message: String) {
            ending = code to message
            events += "ended $code"
            end.countDown()
            if (throwAfterEnd) onEvent("ended $code")
        }
    }

    // One connection on loopback, answered by `script` on a thread of its own.
    private inner class FakeMac : AutoCloseable {
        private val server = ServerSocket(0, 1, loopback)
        val port: Int = server.localPort
        private var socket: Socket? = null
        private var worker: Thread? = null

        fun answer(script: (java.io.InputStream, java.io.OutputStream) -> Unit) {
            worker = thread(name = "fake-mac") {
                runCatching {
                    server.accept().also { socket = it }.use { script(it.getInputStream(), it.getOutputStream()) }
                }
            }
        }

        override fun close() {
            socket?.close()
            server.close()
            worker?.join(WAIT_SECONDS * MILLIS)
        }
    }

    private fun waitUntil(what: String, condition: () -> Boolean) {
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(WAIT_SECONDS)
        while (!condition()) {
            assertTrue(what, System.nanoTime() < deadline)
            Thread.sleep(POLL_MILLIS)
        }
    }

    private companion object {
        const val KEYSYM_A = 0x61
        const val UNKNOWN = 99
        const val BUTTONS_OUT_OF_RANGE = 256
        const val TOO_MANY_CLICKS = 8
        const val WAIT_SECONDS = 20L
        const val MILLIS = 1000L
        const val QUIET_MILLIS = 500L
        const val POLL_MILLIS = 10L
    }
}
