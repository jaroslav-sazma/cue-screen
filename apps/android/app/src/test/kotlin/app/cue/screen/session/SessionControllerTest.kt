package app.cue.screen.session

import androidx.datastore.core.DataStore
import app.cue.screen.core.ConnectConfig
import app.cue.screen.core.CoreClient
import app.cue.screen.core.CoreConnector
import app.cue.screen.core.CueListener
import app.cue.screen.core.Frame
import app.cue.screen.data.Account
import app.cue.screen.data.PasswordSealer
import app.cue.screen.data.SavedPassword
import app.cue.screen.data.SealedSecret
import app.cue.screen.data.Settings
import app.cue.screen.data.SettingsStore
import app.cue.screen.data.Unsealed
import app.cue.screen.screencore.ConnectRequest
import app.cue.screen.screencore.CueEnd
import app.cue.screen.screencore.CueKeyVerdict
import app.cue.screen.screencore.CueResult
import app.cue.screen.screencore.CueDisplaySelection
import app.cue.screen.screencore.CueGesturePhase
import app.cue.screen.screencore.CueGestureSeries
import app.cue.screen.screencore.CueMomentumPhase
import app.cue.screen.screencore.InputCommand.Click
import app.cue.screen.screencore.InputCommand.Key
import app.cue.screen.screencore.InputCommand.Move
import app.cue.screen.screencore.InputCommand.Scroll
import app.cue.screen.screencore.InputCommand.Series
import app.cue.screen.screencore.Keysym
import app.cue.screen.screencore.CueState
import app.cue.screen.screencore.CueStatus
import app.cue.screen.screencore.KnownKeys
import app.cue.screen.screencore.QualityChoice
import app.cue.screen.screencore.RemoteLayout
import app.cue.screen.screencore.SessionEnd
import app.cue.screen.screencore.SessionKind
import app.cue.screen.screencore.FavoriteAccount
import app.cue.screen.screencore.FavoriteMac
import app.cue.screen.screencore.Ipv4Network
import app.cue.screen.screencore.MacAddress
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.yield
import org.junit.jupiter.api.Assertions.assertArrayEquals
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertThrows
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import java.util.Base64
import java.util.concurrent.Executor

// The session against a stand-in for the core and for the Keystore, on one thread as on the main
// one: what is saved, forgotten and pinned, which session a callback belongs to, leaving the app and
// coming back, the display chosen, what reaches the renderer, and the input on its own thread.
class SessionControllerTest {

    @Test
    fun `a typed password is saved once the Mac accepts it`() = session {
        val typed = "secret".toByteArray()
        controller.connect(target(), typed)
        settle()

        assertArrayEquals(ByteArray(typed.size), typed, "the password is zeroed once the core has it")
        assertEquals("secret", connection().password.decodeToString())
        assertTrue(store.value.passwords.isEmpty(), "nothing is saved before the Mac accepts it")

        connection().listener.onSession("Mac", KEY, WIDTH, HEIGHT)
        settle()

        assertEquals("secret", savedPassword()?.decodeToString())
        val active = controller.phase.value as SessionPhase.Active
        assertEquals("Mac", active.macName)
        assertFalse(active.passwordNotSaved)
    }

    @Test
    fun `a typed password that cannot be sealed is not saved, and the user is told`() = session {
        sealer.sealFails = true
        controller.connect(target(), "secret".toByteArray())
        settle()

        assertEquals("secret", connection().password.decodeToString(), "the session goes on")
        assertTrue((controller.phase.value as SessionPhase.Active).passwordNotSaved)

        connection().listener.onSession("Mac", KEY, WIDTH, HEIGHT)
        settle()

        assertTrue(store.value.passwords.isEmpty())
        assertTrue((controller.phase.value as SessionPhase.Active).passwordNotSaved)
    }

    @Test
    fun `a typed password that cannot be sealed forgets the old one`() = session(saved = "old") {
        sealer.sealFails = true
        controller.connect(target(), "typed".toByteArray())
        settle()

        assertEquals("typed", connection().password.decodeToString())
        assertTrue(store.value.passwords.isEmpty(), "the old password would be stale next time")
    }

    @Test
    fun `a typed password the Mac refuses is not saved`() = session {
        controller.connect(target(), "wrong".toByteArray())
        settle()
        connection().listener.onEnded(CueEnd.AUTHENTICATION_FAILED, "refused")
        settle()

        val ended = controller.phase.value as SessionPhase.Ended
        assertEquals(SessionEnd.WRONG_CREDENTIALS, ended.end)
        assertFalse(ended.savedPasswordRefused)
        assertTrue(store.value.passwords.isEmpty())
        assertTrue(connection().client.closed)
    }

    @Test
    fun `turning saving off forgets the saved password`() = session(saved = "old") {
        controller.connect(target(savePassword = false), "typed".toByteArray())
        settle()
        connection().listener.onSession("Mac", KEY, WIDTH, HEIGHT)
        settle()

        assertTrue(store.value.passwords.isEmpty())
    }

    @Test
    fun `a saved password is used, and forgotten when the Mac refuses it`() = session(saved = "old") {
        controller.connect(target(), null)
        settle()
        assertEquals("old", connection().password.decodeToString())

        connection().listener.onEnded(CueEnd.AUTHENTICATION_FAILED, "refused")
        settle()

        assertTrue((controller.phase.value as SessionPhase.Ended).savedPasswordRefused)
        assertTrue(store.value.passwords.isEmpty())
    }

    @Test
    fun `a saved password that does not open is forgotten and nothing is sent`() = session(saved = "old") {
        sealer.unreadable = true
        controller.connect(target(), null)
        settle()

        assertTrue(connector.connections.isEmpty())
        assertTrue((controller.phase.value as SessionPhase.Ended).savedPasswordUnreadable)
        assertTrue(store.value.passwords.isEmpty())
    }

    @Test
    fun `a saved password the Keystore fails to open this time is kept and nothing is sent`() = session(saved = "old") {
        sealer.keystoreFails = true
        controller.connect(target(), null)
        settle()

        assertTrue(connector.connections.isEmpty())
        val ended = controller.phase.value as SessionPhase.Ended
        assertTrue(ended.savedPasswordUnavailable)
        assertFalse(ended.savedPasswordUnreadable)
        assertEquals(1, store.value.passwords.size)

        sealer.keystoreFails = false
        controller.dismiss()
        controller.connect(target(), null)
        settle()
        assertEquals("old", connection().password.decodeToString())
    }

    @Test
    fun `a key the user trusts is pinned when the session starts`() = session {
        controller.connect(target(), "secret".toByteArray())
        settle()
        assertEquals(CueKeyVerdict.DEFER, connection().listener.onServerKey(KEY.copyOf()))
        settle()
        assertEquals(KnownKeys.fingerprint(KEY), (controller.phase.value as SessionPhase.Active).keyPrompt)

        controller.answerKey(trust = true)
        connection().listener.onSession("Mac", KEY, WIDTH, HEIGHT)
        settle()

        assertEquals(listOf("trust true"), connection().client.calls)
        assertArrayEquals(KEY, pinned())
    }

    @Test
    fun `a key the user refuses is not pinned`() = session {
        controller.connect(target(), "secret".toByteArray())
        settle()
        connection().listener.onServerKey(KEY.copyOf())
        settle()

        controller.answerKey(trust = false)
        connection().listener.onSession("Mac", KEY, WIDTH, HEIGHT)
        settle()

        assertEquals(listOf("trust false"), connection().client.calls)
        assertNull(pinned())
    }

    @Test
    fun `a late callback of an ended session changes nothing`() = session {
        controller.connect(target(), "secret".toByteArray())
        settle()
        val first = connection()
        first.listener.onEnded(CueEnd.CLOSED, "closed")
        settle()
        controller.dismiss()

        controller.connect(target(), "secret".toByteArray())
        settle()
        first.listener.onState(CueState.STREAMING)
        first.listener.onEnded(CueEnd.TIMED_OUT, "late")
        settle()

        val phase = controller.phase.value as SessionPhase.Active
        assertEquals(ConnectionState.CONNECTING, phase.state)
        connection().listener.onState(CueState.STREAMING)
        settle()
        assertEquals(ConnectionState.STREAMING, (controller.phase.value as SessionPhase.Active).state)
    }

    @Test
    fun `leaving the app disconnects at once, and coming back connects again with the saved password`() =
        session(saved = "old") {
            controller.connect(target(), null)
            settle()
            val first = connection()
            controller.background()
            settle()

            assertEquals(listOf("disconnect"), first.client.calls)
            assertTrue(first.client.closed)
            assertEquals(SessionPhase.Away(target()), controller.phase.value)

            controller.foreground()
            settle()
            assertEquals(2, connector.connections.size)
            assertEquals("old", connection().password.decodeToString(), "without asking")
            assertTrue(controller.phase.value is SessionPhase.Active)
        }

    @Test
    fun `without a saved password, coming back asks for it, and nothing typed is kept`() =
        session {
            controller.connect(target(savePassword = false), "typed".toByteArray())
            settle()
            controller.background()
            settle()
            controller.foreground()
            settle()

            assertEquals(1, connector.connections.size, "nothing is sent without a password")
            assertEquals(SessionPhase.Away(target(savePassword = false), needsPassword = true), controller.phase.value)
            controller.background()
            controller.foreground()
            settle()
            assertEquals(1, connector.connections.size, "the prompt waits for the user")

            val again = "again".toByteArray()
            controller.reconnect(again)
            settle()
            assertArrayEquals(ByteArray(again.size), again)
            assertEquals("again", connection().password.decodeToString())
            assertTrue(controller.phase.value is SessionPhase.Active)
        }

    @Test
    fun `giving up the prompt ends the session`() = session {
        controller.connect(target(savePassword = false), "typed".toByteArray())
        settle()
        controller.background()
        settle()
        controller.foreground()
        settle()

        controller.disconnect()
        assertEquals(SessionPhase.Idle, controller.phase.value)
        val late = "late".toByteArray()
        controller.reconnect(late)
        settle()
        assertArrayEquals(ByteArray(late.size), late, "a password for no session is wiped")
        assertEquals(1, connector.connections.size)
    }

    @Test
    fun `a session still starting when the app leaves is dropped, and taken up on the way back`() =
        session(saved = "old") {
            controller.connect(target(), null)
            controller.background()
            settle()

            assertTrue(connector.connections.isEmpty())
            assertEquals(SessionPhase.Away(target()), controller.phase.value)
            controller.foreground()
            settle()
            assertEquals("old", connection().password.decodeToString())
        }

    @Test
    fun `coming back before the disconnect has ended connects again at once`() = session(saved = "old") {
        connector.endsOnDisconnect = false
        controller.connect(target(), null)
        settle()
        val first = connection()
        controller.background()
        controller.foreground()
        settle()
        assertEquals(1, connector.connections.size, "the session is still ending")

        first.listener.onEnded(CueEnd.DISCONNECTED, "disconnected")
        settle()
        assertEquals(2, connector.connections.size)
        assertTrue(controller.phase.value is SessionPhase.Active)
    }

    @Test
    fun `an end of its own while the app leaves is the session's end`() = session(saved = "old") {
        connector.endsOnDisconnect = false
        controller.connect(target(), null)
        settle()
        controller.background()
        connection().listener.onEnded(CueEnd.TIMED_OUT, "timed out")
        settle()

        assertEquals(SessionEnd.TIMED_OUT, (controller.phase.value as SessionPhase.Ended).end)
        controller.foreground()
        settle()
        assertEquals(1, connector.connections.size)
    }

    @Test
    fun `the display chosen stays chosen for the next connection`() = session(saved = "old") {
        controller.connect(target(), null)
        settle()
        assertEquals(CueDisplaySelection.MAIN, connection().config.display)
        connection().listener.onLayout(TWO_DISPLAYS, doubleArrayOf(2.0, 1.0), 2940, 1846, 1, 0)
        settle()

        controller.showDisplay(7)
        assertEquals(listOf("select ${CueDisplaySelection.ONE} 7"), connection().client.calls)
        controller.background()
        controller.foreground()
        settle()
        assertEquals(CueDisplaySelection.ONE, connection().config.display)
        assertEquals(7, connection().config.displayId)

        connection().listener.onLayout(TWO_DISPLAYS, doubleArrayOf(2.0, 1.0), 1920, 1080, 7, 0)
        settle()
        controller.showDisplay(1)
        assertEquals(listOf("select ${CueDisplaySelection.MAIN} 0"), connection().client.calls, "main again")
        controller.background()
        controller.foreground()
        settle()
        assertEquals(CueDisplaySelection.MAIN, connection().config.display)
    }

    @Test
    fun `a chosen display the Mac no longer has gives way to the main one`() = session(saved = "old") {
        controller.connect(target(), null)
        settle()
        connection().listener.onLayout(TWO_DISPLAYS, doubleArrayOf(2.0, 1.0), 2940, 1846, 1, 0)
        settle()
        controller.showDisplay(7)
        controller.background()
        controller.foreground()
        settle()

        val main = TWO_DISPLAYS.copyOf(RemoteLayout.DISPLAY_FIELDS)
        connection().listener.onLayout(main, doubleArrayOf(2.0), 2940, 1846, 1, 0)
        settle()
        assertEquals(listOf("select ${CueDisplaySelection.MAIN} 0"), connection().client.calls)
        controller.background()
        controller.foreground()
        settle()
        assertEquals(CueDisplaySelection.MAIN, connection().config.display)
    }

    @Test
    fun `the picture and the pointer go to the feed`() = session {
        controller.connect(target(), "secret".toByteArray())
        settle()
        val feed = (controller.phase.value as SessionPhase.Active).feed
        val changes = mutableListOf<Boolean>()
        feed.watch { changes += it }
        val listener = connection().listener
        listener.onFrameReady()
        listener.onCursor(3, ByteArray(16), 2, 2, 1, 1)
        listener.onCursorPosition(30, 40)
        assertTrue(feed.pointer.visible)
        listener.onStatus(CueStatus.POINTER_HIDDEN)
        assertFalse(feed.pointer.visible)
        listener.onStatus(CueStatus.POINTER_SHOWN)
        assertEquals(listOf(true, false, false, false, false), changes)
        assertEquals(30 to 40, feed.pointer.x to feed.pointer.y)
    }

    @Test
    fun `input goes off the caller's thread in order, a move merging only with the moves beside it`() = session {
        controller.connect(target(), "secret".toByteArray())
        settle()
        controller.send(listOf(Move(1, 1, 0), Move(2, 2, 0)))
        controller.send(listOf(Move(3, 3, 0), Click(3, 3, 1, 1), Move(4, 4, 1), Move(5, 5, 1), Click(5, 5, 0, 1)))
        assertTrue(connection().client.inputs.isEmpty(), "nothing on the caller's thread")
        assertEquals(1, input.pending, "one turn of the input thread")

        input.run()
        assertEquals(
            listOf("pointer 3 3 0", "click 3 3 1 1", "pointer 5 5 1", "click 5 5 0 1"),
            connection().client.inputs,
        )
    }

    @Test
    fun `a Mac without the click message gets a plain pointer event for each press and release`() = session {
        controller.connect(target(), "secret".toByteArray())
        settle()
        connection().client.clickUnsupported = true
        controller.send(listOf(Click(7, 8, 2, 1), Click(7, 8, 0, 1)))
        input.run()
        assertEquals(
            listOf("click 7 8 2 1", "pointer 7 8 2", "click 7 8 0 1", "pointer 7 8 0"),
            connection().client.inputs,
        )
    }

    @Test
    fun `a trackpad's scroll goes with its gesture scroll, and as natural scrolling gives it`() = session {
        controller.connect(target(), "secret".toByteArray())
        settle()
        controller.send(
            listOf(
                Series(true, 10, 20),
                Scroll(0, -25, 10, 20, CueGesturePhase.BEGAN, CueMomentumPhase.NONE, gesture = true),
                Scroll(0, 0, 10, 20, CueGesturePhase.NONE, CueMomentumPhase.ENDED, gesture = false),
            ),
        )
        input.run()
        assertEquals(
            listOf(
                "series true ${CueGestureSeries.SCROLL} 10 20",
                "gesture 0.0 -25.0 true ${CueGesturePhase.BEGAN} 0 10 20",
                "scroll 0 -25 10 20 ${CueGesturePhase.BEGAN} ${CueMomentumPhase.NONE} true",
                "scroll 0 0 10 20 ${CueGesturePhase.NONE} ${CueMomentumPhase.ENDED} true",
            ),
            connection().client.inputs,
        )
    }

    @Test
    fun `a Mac without the scroll message scrolls by wheel bits, never while a button is held`() = session {
        controller.connect(target(), "secret".toByteArray())
        settle()
        connection().client.scrollUnsupported = true
        controller.send(listOf(Scroll(0, -15, 10, 20, CueGesturePhase.CHANGED, CueMomentumPhase.NONE, false)))
        controller.send(listOf(Key(Keysym.UP, true)))
        controller.send(listOf(Scroll(0, -5, 10, 20, CueGesturePhase.CHANGED, CueMomentumPhase.NONE, false)))
        controller.send(listOf(Scroll(0, 30, 10, 20, CueGesturePhase.CHANGED, CueMomentumPhase.NONE, false, 1)))
        input.run()
        val scroll = { dy: Int -> "scroll 0 $dy 10 20 ${CueGesturePhase.CHANGED} ${CueMomentumPhase.NONE} true" }
        assertEquals(
            listOf(
                scroll(-15),
                "pointer 10 20 16",
                "pointer 10 20 0",
                "key ${Keysym.UP} true",
                scroll(-5),
                "pointer 10 20 16",
                "pointer 10 20 0",
                scroll(30),
            ),
            connection().client.inputs,
            "the 5 points short of a line go with the next scroll",
        )
    }

    @Test
    fun `a call that throws leaves the rest of the input for the next send`() = session {
        controller.connect(target(), "secret".toByteArray())
        settle()
        val client = connection().client
        client.throwsOnce = true
        controller.send(listOf(Key(Keysym.UP, true), Key(Keysym.UP, false)))
        assertThrows(IllegalStateException::class.java) { input.run() }
        assertEquals(listOf("key ${Keysym.UP} true"), client.inputs)

        controller.send(listOf(Key(Keysym.LEFT, true)))
        assertEquals(1, input.pending, "the queue starts again")
        input.run()
        assertEquals(
            listOf("key ${Keysym.UP} true", "key ${Keysym.UP} false", "key ${Keysym.LEFT} true"),
            client.inputs,
        )
    }

    @Test
    fun `input waiting when its session ends goes to that session's client and no other`() = session {
        controller.connect(target(), "secret".toByteArray())
        settle()
        val first = connection()
        controller.send(listOf(Key(Keysym.CONTROL_L, true)))
        first.listener.onEnded(CueEnd.TIMED_OUT, "timed out")
        settle()
        controller.send(listOf(Key(Keysym.CONTROL_L, false)))
        controller.dismiss()
        controller.connect(target(), "secret".toByteArray())
        settle()
        input.run()

        assertEquals(listOf("key ${Keysym.CONTROL_L} true"), first.client.inputs)
        assertTrue(connection().client.inputs.isEmpty())
    }

    @Test
    fun `no input goes before the core has started`() = session {
        controller.send(listOf(Key(Keysym.UP, true)))
        controller.connect(target(), "secret".toByteArray())
        controller.send(listOf(Key(Keysym.UP, true)))
        assertEquals(0, input.pending)
    }

    @Test
    fun `the pointer drawn goes where the input moved it, at once`() = session {
        controller.connect(target(), "secret".toByteArray())
        settle()
        val feed = (controller.phase.value as SessionPhase.Active).feed
        controller.send(listOf(Move(10, 20, 0), Click(30, 40, 1, 1), Key(Keysym.UP, true)))
        assertEquals(Triple(30, 40, true), Triple(feed.pointer.x, feed.pointer.y, feed.pointer.positioned))
    }

    @Test
    fun `a favourite that can be woken gets a packet, and is tried again while the Mac wakes`() =
        session(favorites = listOf(favorite())) {
            val typed = "secret".toByteArray()
            controller.connect(favoriteTarget(), typed)
            settle()

            assertEquals(listOf(HARDWARE to HOME), link.wakes)
            connection().listener.onEnded(CueEnd.UNREACHABLE, "unreachable")
            settle()

            assertEquals(listOf(3_000L), clock.waits)
            assertEquals(2, connector.connections.size, "tried again after the wait")
            assertEquals(2, link.wakes.size, "with another packet")
            assertEquals("secret", connection().password.decodeToString(), "with the password typed")
            assertEquals(ConnectionState.WAKING, (controller.phase.value as SessionPhase.Active).state)
            connection().listener.onState(CueState.CONNECTING)
            settle()
            assertEquals(ConnectionState.WAKING, (controller.phase.value as SessionPhase.Active).state)

            connection().listener.onSession("Mac", KEY, WIDTH, HEIGHT)
            settle()
            assertEquals("secret", savedPassword()?.decodeToString(), "saved once the Mac accepts it")
            connection().listener.onEnded(CueEnd.UNREACHABLE, "unreachable")
            settle()
            assertTrue(controller.phase.value is SessionPhase.Ended, "a session that logged in is not tried again")
            assertEquals(2, connector.connections.size)
        }

    @Test
    fun `the attempts end 45 s after the first`() = session(favorites = listOf(favorite())) {
        controller.connect(favoriteTarget(), "secret".toByteArray())
        settle()
        repeat(20) {
            connection().listener.onEnded(CueEnd.TIMED_OUT, "timed out")
            settle()
            clock.advance(10_000L - 3_000L)
        }

        assertEquals(SessionEnd.TIMED_OUT, (controller.phase.value as SessionPhase.Ended).end)
        assertEquals(List(5) { 3_000L }, clock.waits, "at 0, 10, 20, 30 and 40 s; not at 50 s")
    }

    @Test
    fun `an end that waking does not explain is not tried again`() = session(favorites = listOf(favorite())) {
        controller.connect(favoriteTarget(), "secret".toByteArray())
        settle()
        connection().listener.onEnded(CueEnd.AUTHENTICATION_FAILED, "refused")
        settle()

        assertEquals(SessionEnd.WRONG_CREDENTIALS, (controller.phase.value as SessionPhase.Ended).end)
        assertEquals(1, connector.connections.size)
    }

    @Test
    fun `on another network no packet goes, and a Mac that cannot be woken is not waited for`() =
        session(favorites = listOf(favorite())) {
            link.network = checkNotNull(Ipv4Network.parse("10.20.0.0/16"))
            controller.connect(favoriteTarget(), "secret".toByteArray())
            settle()
            connection().listener.onEnded(CueEnd.UNREACHABLE, "unreachable")
            settle()

            assertTrue(link.wakes.isEmpty())
            assertEquals(SessionEnd.UNREACHABLE, (controller.phase.value as SessionPhase.Ended).end)
        }

    @Test
    fun `before the system reports this device's networks, a Mac that can be woken is waited for`() =
        session(favorites = listOf(favorite())) {
            link.network = null
            link.knowsNetworks = false
            controller.connect(favoriteTarget(), "secret".toByteArray())
            settle()
            assertTrue(link.wakes.isEmpty())

            link.network = HOME
            link.knowsNetworks = true
            connection().listener.onEnded(CueEnd.UNREACHABLE, "unreachable")
            settle()

            assertEquals(2, connector.connections.size, "tried again after the wait")
            assertEquals(listOf(HARDWARE to HOME), link.wakes, "with the packet, now that the network is known")
        }

    @Test
    fun `a Mac with a Bonjour name is waited for, which a sleep proxy may wake`() =
        session(favorites = listOf(favorite(hardware = null, network = null, bonjourName = "Studio"))) {
            controller.connect(favoriteTarget(), "secret".toByteArray())
            settle()
            connection().listener.onEnded(CueEnd.UNREACHABLE, "unreachable")
            settle()

            assertTrue(link.wakes.isEmpty())
            assertEquals(2, connector.connections.size)
        }

    @Test
    fun `disconnecting while the Mac wakes ends the attempts`() = session(favorites = listOf(favorite())) {
        clock.holding = true
        controller.connect(favoriteTarget(), "secret".toByteArray())
        settle()
        connection().listener.onEnded(CueEnd.UNREACHABLE, "unreachable")
        settle()
        controller.disconnect()
        clock.release()
        settle()

        assertEquals(SessionPhase.Idle, controller.phase.value)
        assertEquals(1, connector.connections.size)
    }

    @Test
    fun `leaving the app while the Mac wakes keeps nothing typed`() = session(favorites = listOf(favorite())) {
        clock.holding = true
        controller.connect(favoriteTarget(), "secret".toByteArray())
        settle()
        connection().listener.onEnded(CueEnd.UNREACHABLE, "unreachable")
        settle()
        controller.background()
        clock.release()
        settle()
        controller.foreground()
        settle()

        assertEquals(SessionPhase.Away(favoriteTarget(), needsPassword = true), controller.phase.value)
        assertEquals(1, connector.connections.size)
    }

    @Test
    fun `the network the Mac is on is learned after a login, for its hardware address`() =
        session(favorites = listOf(favorite(network = null))) {
            controller.connect(favoriteTarget(), "secret".toByteArray())
            settle()
            assertTrue(link.lookups.isEmpty(), "nothing before the login")
            connection().listener.onSession("Mac", KEY, WIDTH, HEIGHT)
            settle()

            assertEquals(listOf(HOST), link.lookups)
            assertEquals(HOME.text, store.value.favorites.single().wakeNetwork)
        }

    @Test
    fun `without a hardware address nothing is learned`() =
        session(favorites = listOf(favorite(hardware = null, network = null))) {
            controller.connect(favoriteTarget(), "secret".toByteArray())
            settle()
            connection().listener.onSession("Mac", KEY, WIDTH, HEIGHT)
            settle()

            assertTrue(link.lookups.isEmpty())
            assertNull(store.value.favorites.single().wakeNetwork)
        }

    @Test
    fun `a favourite's account keeps the display chosen in the settings`() =
        session(saved = "old", favorites = listOf(favorite(display = 7))) {
            controller.connect(favoriteTarget(), null)
            settle()
            assertEquals(CueDisplaySelection.ONE, connection().config.display, "the display kept before")
            assertEquals(7, connection().config.displayId)
            connection().listener.onLayout(TWO_DISPLAYS, doubleArrayOf(2.0, 1.0), 1920, 1080, 7, 0)
            settle()

            controller.showDisplay(1)
            settle()
            assertNull(store.value.favorites.single().accounts.single().display, "the main one again")
            controller.showDisplay(7)
            settle()
            assertEquals(7, store.value.favorites.single().accounts.single().display)
        }

    private fun target(savePassword: Boolean = true) =
        Target(ConnectRequest(HOST, PORT, USER), SessionKind.OWN, QualityChoice.ADAPTIVE, savePassword)

    private fun Harness.favoriteTarget(): Target = checkNotNull(Target.of(store.value.favorites, ACCOUNT_ID))

    @Suppress("LongParameterList")
    private class Harness(
        val controller: SessionController,
        val input: ManualExecutor,
        val store: MemoryStore,
        val sealer: FakeSealer,
        val connector: FakeConnector,
        private val settings: SettingsStore,
        val link: FakeLink,
        val clock: FakeClock,
    ) {
        fun connection(): Connection = connector.connections.last()

        suspend fun savedPassword(): ByteArray? = store.value.passwords.singleOrNull()
            ?.let { (sealer.open(it.sealed, ACCOUNT) as? Unsealed.Opened)?.plain }

        suspend fun pinned(): ByteArray? = settings.pinnedKey(HOST, PORT)

        // Everything runs on the test's one thread, so a few turns let what is queued run.
        suspend fun settle() = repeat(SETTLE_TURNS) { yield() }
    }

    private fun session(
        saved: String? = null,
        favorites: List<FavoriteMac> = emptyList(),
        test: suspend Harness.() -> Unit,
    ) = runBlocking {
            val scope = CoroutineScope(coroutineContext + Job(coroutineContext[Job]))
            val sealer = FakeSealer()
            val passwords = listOfNotNull(
                saved?.let {
                    val sealed = checkNotNull(sealer.seal(it.toByteArray(), ACCOUNT))
                    SavedPassword(KnownKeys.normalizedHost(HOST), PORT, USER, sealed)
                },
            )
            val store = MemoryStore(Settings(passwords = passwords, favorites = favorites))
            val settings = SettingsStore(store, sealer)
            val connector = FakeConnector()
            val input = ManualExecutor()
            val link = FakeLink()
            val clock = FakeClock()
            val controller = SessionController(
                scope,
                settings,
                connector,
                InputQueue(input),
                link = link,
                clock = clock::now,
                pause = clock::pause,
            )
            try {
                Harness(controller, input, store, sealer, connector, settings, link, clock).test()
            } finally {
                scope.cancel()
            }
        }

    // The Wi-Fi the device is on, which a packet goes out on when it is the Mac's.
    private class FakeLink : LocalLink {
        var network: Ipv4Network? = HOME
        var learned: Ipv4Network? = HOME
        val wakes = mutableListOf<Pair<MacAddress, Ipv4Network>>()
        val lookups = mutableListOf<String>()
        override var knowsNetworks = true

        override suspend fun wake(address: MacAddress, network: Ipv4Network): Boolean {
            if (network != this.network) return false
            wakes += address to network
            return true
        }

        override suspend fun networkOf(host: String): Ipv4Network? = learned.also { lookups += host }
    }

    // Time moves only when a wait passes, or the test moves it; a held wait passes when released.
    private class FakeClock {
        private var millis = 0L
        val waits = mutableListOf<Long>()
        var holding = false
        private var held: CompletableDeferred<Unit>? = null

        fun now(): Long = millis

        fun advance(by: Long) {
            millis += by
        }

        suspend fun pause(millis: Long) {
            waits += millis
            if (holding) CompletableDeferred<Unit>().also { held = it }.await()
            this.millis += millis
        }

        fun release() {
            held?.complete(Unit)
        }
    }

    // The input thread, one turn at a time when the test says.
    private class ManualExecutor : Executor {
        private val tasks = ArrayDeque<Runnable>()
        val pending: Int get() = tasks.size

        override fun execute(command: Runnable) {
            tasks.addLast(command)
        }

        fun run() {
            while (tasks.isNotEmpty()) tasks.removeFirst().run()
        }
    }

    private class MemoryStore(initial: Settings) : DataStore<Settings> {
        private val state = MutableStateFlow(initial)
        val value: Settings get() = state.value
        override val data: Flow<Settings> = state

        override suspend fun updateData(transform: suspend (t: Settings) -> Settings): Settings =
            transform(state.value).also { state.value = it }
    }

    // Binds the account as the Keystore's sealing does, without any secrecy.
    private class FakeSealer : PasswordSealer {
        var unreadable = false
        var keystoreFails = false
        var sealFails = false

        override suspend fun seal(plain: ByteArray, account: Account): SealedSecret? =
            SealedSecret(bound(account), Base64.getEncoder().encodeToString(plain)).takeUnless { sealFails }

        override suspend fun open(sealed: SealedSecret, account: Account): Unsealed = when {
            keystoreFails -> Unsealed.Failed
            unreadable || sealed.iv != bound(account) -> Unsealed.Invalid
            else -> Unsealed.Opened(Base64.getDecoder().decode(sealed.data))
        }

        private fun bound(account: Account) =
            "${KnownKeys.normalizedHost(account.host)}:${account.port}:${account.user}"
    }

    private class Connection(
        val config: ConnectConfig,
        val password: ByteArray,
        val listener: CueListener,
        val client: FakeClient,
    )

    private class FakeConnector : CoreConnector {
        val connections = mutableListOf<Connection>()
        var endsOnDisconnect = true

        override fun connect(config: ConnectConfig, password: ByteArray, listener: CueListener): CoreClient {
            val connection = Connection(config, password.copyOf(), listener, FakeClient(listener, endsOnDisconnect))
            password.fill(0)
            connections += connection
            return connection.client
        }
    }

    // A disconnect ends the session the way the core does, from its own call unless told not to.
    private class FakeClient(private val listener: CueListener, private val endsOnDisconnect: Boolean) : CoreClient {
        val calls = mutableListOf<String>()
        val inputs = mutableListOf<String>()
        var closed = false
        var clickUnsupported = false
        var scrollUnsupported = false
        var throwsOnce = false

        override fun trustKey(trust: Boolean): Int = CueResult.OK.also { calls += "trust $trust" }

        override fun pause(): Int = CueResult.OK.also { calls += "pause" }

        override fun resume(): Int = CueResult.OK.also { calls += "resume" }

        override fun selectDisplay(selection: Int, displayId: Int): Int =
            CueResult.OK.also { calls += "select $selection $displayId" }

        override fun disconnect() {
            calls += "disconnect"
            if (endsOnDisconnect) listener.onEnded(CueEnd.DISCONNECTED, "disconnected")
        }

        override fun key(keysym: Int, down: Boolean): Int = input("key $keysym $down")

        override fun pointer(x: Int, y: Int, buttons: Int): Int = input("pointer $x $y $buttons")

        override fun click(x: Int, y: Int, buttons: Int, clicks: Int): Int =
            input("click $x $y $buttons $clicks").takeUnless { clickUnsupported } ?: CueResult.UNSUPPORTED

        override fun scroll(dx: Int, dy: Int, x: Int, y: Int, phase: Int, momentum: Int, natural: Boolean): Int =
            input("scroll $dx $dy $x $y $phase $momentum $natural").takeUnless { scrollUnsupported }
                ?: CueResult.UNSUPPORTED

        override fun gestureSeries(begin: Boolean, series: Int, x: Int, y: Int): Int =
            input("series $begin $series $x $y")

        override fun gestureScroll(dx: Float, dy: Float, natural: Boolean, phase: Int, mask: Int, x: Int, y: Int): Int =
            input("gesture $dx $dy $natural $phase $mask $x $y")

        private fun input(call: String): Int {
            inputs += call
            if (throwsOnce) {
                throwsOnce = false
                error("thrown")
            }
            return CueResult.OK
        }

        override fun <T> withFrame(dirty: IntArray, read: (Frame) -> T): T? = null

        override fun close() {
            closed = true
        }
    }

    private companion object {
        const val HOST = "Mac.local"
        const val PORT = 5900
        const val USER = "alice"
        const val WIDTH = 1920
        const val HEIGHT = 1080
        const val SETTLE_TURNS = 20
        val ACCOUNT = Account(HOST, PORT, USER)
        val KEY = ByteArray(32) { it.toByte() }
        const val MAC_ID = "mac"
        const val ACCOUNT_ID = "account"
        val HOME: Ipv4Network = checkNotNull(Ipv4Network.parse("192.168.1.0/24"))
        val HARDWARE: MacAddress = checkNotNull(MacAddress.parse("a4:83:e7:01:02:03"))

        fun favorite(
            hardware: MacAddress? = HARDWARE,
            network: Ipv4Network? = HOME,
            bonjourName: String? = null,
            savePassword: Boolean = true,
            display: Int? = null,
        ) = FavoriteMac(
            id = MAC_ID,
            host = HOST,
            port = PORT,
            bonjourName = bonjourName,
            hardwareAddress = hardware?.text,
            wakeNetwork = network?.text,
            accounts = listOf(FavoriteAccount(ACCOUNT_ID, USER, savePassword = savePassword, display = display)),
        )

        // The main display 1 at 2x and display 7 beside it, as the core packs them.
        val TWO_DISPLAYS = intArrayOf(
            1, 0x01, 0, 0, 1470, 923, 0, 0, 2940, 1846, 0, 0, 2940, 1846,
            7, 0, 1470, 0, 1920, 1080, 2940, 0, 1920, 1080, 0, 0, 0, 0,
        )
    }
}
