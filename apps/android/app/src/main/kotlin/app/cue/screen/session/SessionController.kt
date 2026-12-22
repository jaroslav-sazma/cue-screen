package app.cue.screen.session

import android.util.Log
import app.cue.screen.core.ConnectConfig
import app.cue.screen.core.CoreClient
import app.cue.screen.core.CoreConnector
import app.cue.screen.core.CueClient
import app.cue.screen.core.CueListener
import app.cue.screen.data.Account
import app.cue.screen.data.SealedSecret
import app.cue.screen.data.SettingsStore
import app.cue.screen.data.StoredPassword
import app.cue.screen.screencore.CueEnd
import app.cue.screen.screencore.CueKeyVerdict
import app.cue.screen.screencore.CueStatus
import app.cue.screen.screencore.DisplayChoice
import app.cue.screen.screencore.Endpoint
import app.cue.screen.screencore.InputCommand
import app.cue.screen.screencore.KnownKeys
import app.cue.screen.screencore.RemoteLayout
import app.cue.screen.screencore.SessionEnd
import app.cue.screen.screencore.WakeRetry
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

// The one session the app holds, which outlives the screens: it lives in the application, on the
// main thread. The core's callbacks are posted to it there, each tagged with the session it
// belongs to, so that a late one of an ended session changes nothing. A session runs only while
// the app is in front: leaving the app disconnects it at once, and coming back connects again to
// the same Mac, with the saved password or, without one, once the user types it; nothing of a
// typed password is kept meanwhile. The display the user chose stays chosen for the Mac's account
// while the app runs, for every connection to it, and a favourite's account keeps it in the
// settings. Connecting to a favourite that can be woken sends it a Wake-on-LAN packet first, and a
// connection that fails while the Mac may be waking is tried again a moment later, keeping the
// typed password only for those attempts. The input goes to the Mac through `input`, off the main
// thread.
@Suppress("TooManyFunctions", "LongParameterList") // the session's whole surface for the screens
class SessionController(
    private val scope: CoroutineScope,
    private val settings: SettingsStore,
    private val connector: CoreConnector = CueClient.connector,
    private val input: InputQueue = InputQueue(),
    private val link: LocalLink = LocalLink.None,
    private val clock: () -> Long = { System.nanoTime() / NANOS_PER_MILLI },
    private val pause: suspend (Long) -> Unit = { delay(it) },
) {

    private val mutablePhase = MutableStateFlow<SessionPhase>(SessionPhase.Idle)
    val phase: StateFlow<SessionPhase> = mutablePhase.asStateFlow()

    private var generation = 0
    private var client: CoreClient? = null
    private var offeredKey: ByteArray? = null
    private var pendingPassword: SealedSecret? = null
    private var usedSavedPassword = false
    private var inBackground = false
    // The disconnect that leaving the app asked for, whose end is the move away.
    private var leaving = false
    // The disconnect the user asked for, which no attempt to wake the Mac outlasts.
    private var stopping = false
    private var loggedIn = false
    private var wakeRetry: WakeRetry? = null
    // A copy of the typed password for the attempts while the Mac wakes, zeroed once it is in or
    // the attempts end.
    private var retryPassword: ByteArray? = null
    // A display the user chose, or the main one as null, for this run of the app.
    private val chosenDisplays = mutableMapOf<Account, Int?>()

    // Zeroes `password` once the core has its copy; null uses the password saved for the account.
    // The switch to save it decides: on, the password typed is saved once the Mac accepts it; off,
    // a saved one is forgotten. A saved password that can never open is forgotten, one the Keystore
    // fails to open this time is kept, and either way the session ends before it starts.
    fun connect(target: Target, password: ByteArray?) {
        if (mutablePhase.value is SessionPhase.Active) {
            password?.fill(0)
            return
        }
        start(target, password, resuming = false)
    }

    // The password typed for a session the app left without a saved one.
    fun reconnect(password: ByteArray) {
        val away = mutablePhase.value as? SessionPhase.Away
        if (away == null) {
            password.fill(0)
            return
        }
        start(away.target, password, resuming = false)
    }

    private fun start(target: Target, password: ByteArray?, resuming: Boolean) {
        forgetRetry()
        loggedIn = false
        stopping = false
        attempt(target, password, resuming, waking = false)
    }

    // An attempt while the Mac wakes keeps what the first one sealed to save, and wakes it again.
    @Suppress("CyclomaticComplexMethod", "LongMethod") // one attempt, from the password to the core
    private fun attempt(target: Target, password: ByteArray?, resuming: Boolean, waking: Boolean) {
        val session = ++generation
        val feed = PictureFeed()
        val state = if (waking) ConnectionState.WAKING else ConnectionState.CONNECTING
        mutablePhase.value = SessionPhase.Active(target, state = state, feed = feed)
        scope.launch {
            val stored = if (password == null) settings.openPassword(target.account) else StoredPassword.None
            if (endedUnopened(session, target, stored)) return@launch
            if (resuming && stored == StoredPassword.None) {
                if (session == generation) mutablePhase.value = SessionPhase.Away(target, needsPassword = true)
                return@launch
            }
            val saved = (stored as? StoredPassword.Opened)?.password
            val secret = password ?: saved ?: ByteArray(0)
            val sealing = if (waking) null else sealNew(target, password)
            val pinned = settings.pinnedKey(target.request.host, target.request.port)
            val woke = wake(target)
            if (session != generation) {
                secret.fill(0)
                return@launch
            }
            usedSavedPassword = saved != null
            if (sealing != null) {
                pendingPassword = (sealing as? Sealing.Sealed)?.secret
                if (sealing == Sealing.Failed) active { it.copy(passwordNotSaved = true) }
            }
            if (!waking && (woke || target.favorite?.bonjourName != null)) {
                wakeRetry = WakeRetry(clock(), target.request.host)
                retryPassword = password?.copyOf()
            }
            val display = DisplayChoice.request(chosenDisplay(target))
            val config = ConnectConfig(
                host = target.request.host,
                port = target.request.port,
                user = target.request.user,
                session = target.kind.code,
                quality = target.quality.code,
                pinnedKey = pinned,
                display = display.selection,
                displayId = display.displayId,
            )
            val listener = Listener(session, feed)
            val started = connector.connect(config, secret, listener)
            if (started == null) {
                finish(session, CueEnd.INTERNAL)
                return@launch
            }
            client = started
            feed.attach(started)
        }
    }

    private fun endedUnopened(session: Int, target: Target, stored: StoredPassword): Boolean {
        if (stored != StoredPassword.Unreadable && stored != StoredPassword.Unavailable) return false
        if (session == generation) {
            mutablePhase.value = SessionPhase.Ended(
                target,
                SessionEnd.DISCONNECTED,
                CueEnd.DISCONNECTED,
                savedPasswordUnreadable = stored == StoredPassword.Unreadable,
                savedPasswordUnavailable = stored == StoredPassword.Unavailable,
            )
        }
        return true
    }

    fun answerKey(trust: Boolean) {
        val active = mutablePhase.value as? SessionPhase.Active ?: return
        if (active.keyPrompt == null) return
        mutablePhase.value = active.copy(keyPrompt = null)
        if (!trust) offeredKey = null
        client?.trustKey(trust)
    }

    // Before the core has started, nothing is left to stop; a session the app left, or one waiting
    // for the Mac to wake, is not taken up again.
    fun disconnect() {
        leaving = false
        stopping = true
        val active = client
        when {
            active != null -> active.disconnect()
            mutablePhase.value is SessionPhase.Active || mutablePhase.value is SessionPhase.Away -> {
                generation++
                pendingPassword = null
                forgetRetry()
                mutablePhase.value = SessionPhase.Idle
            }
        }
    }

    // Shows another of the Mac's displays, and remembers it for the account: the main display is
    // remembered as no choice, so that a later connection follows the Mac's main display.
    fun showDisplay(id: Int) {
        val active = mutablePhase.value as? SessionPhase.Active ?: return
        val display = active.layout?.displays?.firstOrNull { it.id == id } ?: return
        val chosen = DisplayChoice.remembered(display)
        rememberDisplay(active.target, chosen)
        val request = DisplayChoice.request(chosen)
        client?.selectDisplay(request.selection, request.displayId)
    }

    private fun rememberDisplay(target: Target, display: Int?) {
        chosenDisplays[displayKey(target)] = display
        val favorite = target.favorite ?: return
        scope.launch { settings.rememberDisplay(favorite.accountId, display) }
    }

    private fun chosenDisplay(target: Target): Int? {
        val key = displayKey(target)
        return if (key in chosenDisplays) chosenDisplays[key] else target.favorite?.display
    }

    // The gestures' input for the Mac of the session that runs, once its client has started. The
    // pointer drawn goes where the input moves the Mac's at once, rather than when the Mac reports
    // it.
    fun send(commands: List<InputCommand>) {
        val started = client ?: return
        val active = mutablePhase.value as? SessionPhase.Active ?: return
        when (val moved = commands.lastOrNull { it is InputCommand.Move || it is InputCommand.Click }) {
            is InputCommand.Move -> active.feed.pointerMoved(moved.x, moved.y)
            is InputCommand.Click -> active.feed.pointerMoved(moved.x, moved.y)
            else -> Unit
        }
        input.send(started, commands)
    }

    fun forgetKey(host: String, port: Int) {
        scope.launch { settings.forgetPin(host, port) }
        dismiss()
    }

    fun dismiss() {
        if (mutablePhase.value is SessionPhase.Ended) mutablePhase.value = SessionPhase.Idle
    }

    // The app as a whole, ProcessLifecycleOwner's start and stop: a rotation is neither. A session
    // still starting has no client to disconnect and is simply dropped.
    fun background() {
        inBackground = true
        val active = mutablePhase.value as? SessionPhase.Active ?: return
        val started = client
        if (started != null) {
            leaving = true
            started.disconnect()
        } else {
            generation++
            pendingPassword = null
            forgetRetry()
            mutablePhase.value = SessionPhase.Away(active.target)
        }
    }

    fun foreground() {
        inBackground = false
        val away = mutablePhase.value as? SessionPhase.Away ?: return
        if (!away.needsPassword) start(away.target, null, resuming = true)
    }

    private fun post(session: Int, change: () -> Unit) {
        scope.launch { if (session == generation) change() }
    }

    private fun active(change: (SessionPhase.Active) -> SessionPhase.Active) {
        mutablePhase.update { phase -> if (phase is SessionPhase.Active) change(phase) else phase }
    }

    // A disconnect the move away asked for ends in Away, which an app already back takes up again
    // at once; a failure while the Mac may be waking is tried again; any other end, which may have
    // come first, is the session's end.
    private fun finish(session: Int, code: Int) {
        val active = (mutablePhase.value as? SessionPhase.Active)?.takeIf { session == generation } ?: return
        val end = SessionEnd.of(code)
        val target = active.target
        active.feed.detach()
        client?.close()
        client = null
        offeredKey = null
        val left = leaving && end == SessionEnd.DISCONNECTED
        leaving = false
        if (left || !retried(session, target, end)) ended(target, end, code, left)
    }

    private fun ended(target: Target, end: SessionEnd, code: Int, left: Boolean) {
        pendingPassword = null
        forgetRetry()
        val refused = end == SessionEnd.WRONG_CREDENTIALS && usedSavedPassword
        if (refused) scope.launch { settings.forgetPassword(target.account) }
        when {
            !left -> mutablePhase.value = SessionPhase.Ended(target, end, code, savedPasswordRefused = refused)
            inBackground -> mutablePhase.value = SessionPhase.Away(target)
            else -> start(target, null, resuming = true)
        }
    }

    // The next attempt waits in the phase of waking, and goes only if nothing else happened since.
    private fun retried(session: Int, target: Target, end: SessionEnd): Boolean {
        val wait = wakeRetry?.takeIf { !loggedIn && !stopping }?.retry(end, clock()) ?: return false
        Log.i(TAG, "The Mac did not answer; trying again while it wakes")
        mutablePhase.value = SessionPhase.Active(target, state = ConnectionState.WAKING)
        scope.launch {
            pause(wait)
            val waiting = (mutablePhase.value as? SessionPhase.Active)?.state == ConnectionState.WAKING
            if (session == generation && waiting && client == null) {
                attempt(target, retryPassword?.copyOf(), resuming = false, waking = true)
            }
        }
        return true
    }

    private fun forgetRetry() {
        wakeRetry = null
        retryPassword?.fill(0)
        retryPassword = null
    }

    // A favourite with a hardware address and the network to send it on, while this device is on
    // that network, or may be: right after the app comes to the front the system may not have
    // reported this device's networks yet, and the attempts while the Mac wakes send the packet
    // again.
    private suspend fun wake(target: Target): Boolean {
        val address = target.favorite?.hardwareAddress
        val network = target.favorite?.wakeNetwork
        if (address == null || network == null) return false
        return link.wake(address, network) || !link.knowsNetworks
    }

    // The network the Mac's hardware address goes to, learned once a login has shown where the Mac
    // is, for as long as the favourite keeps that address.
    private fun learnNetwork(target: Target) {
        val favorite = target.favorite?.takeIf { it.hardwareAddress != null } ?: return
        val reached = Endpoint(KnownKeys.normalizedHost(target.request.host), target.request.port)
        scope.launch {
            val network = link.networkOf(target.request.host) ?: return@launch
            if (network != favorite.wakeNetwork) settings.learnNetwork(favorite.macId, reached, network)
        }
    }

    private fun sessionStarted(name: String, key: ByteArray, width: Int, height: Int) {
        val target = (mutablePhase.value as? SessionPhase.Active)?.target ?: return
        loggedIn = true
        forgetRetry()
        learnNetwork(target)
        val trusted = offeredKey
        if (trusted != null && trusted.contentEquals(key)) {
            scope.launch { settings.pin(target.request.host, target.request.port, key) }
        }
        offeredKey = null
        pendingPassword?.let { sealed -> scope.launch { settings.savePassword(target.account, sealed) } }
        pendingPassword = null
        active { it.copy(macName = name, framebufferWidth = width, framebufferHeight = height) }
    }

    // A display chosen on an earlier connection that the Mac no longer has gives way to the main
    // one.
    private fun laidOut(layout: RemoteLayout) {
        val active = mutablePhase.value as? SessionPhase.Active ?: return
        if (DisplayChoice.isGone(layout, chosenDisplay(active.target))) {
            rememberDisplay(active.target, null)
            val main = DisplayChoice.request(null)
            client?.selectDisplay(main.selection, main.displayId)
        }
        mutablePhase.value = active.copy(layout = layout)
    }

    private fun displayKey(target: Target): Account =
        Account(KnownKeys.normalizedHost(target.request.host), target.request.port, target.request.user)

    // Called on the core's thread: every change of the session goes to the main thread, while the
    // picture and the pointer go straight to the feed, which the renderer reads on its own thread.
    @Suppress("TooManyFunctions") // one method per callback of the core
    private inner class Listener(private val session: Int, private val feed: PictureFeed) : CueListener {

        // An attempt while the Mac wakes says so until the Mac answers.
        override fun onState(state: Int) {
            val known = ConnectionState.of(state) ?: return
            post(session) {
                active { phase ->
                    val waking = phase.state == ConnectionState.WAKING && known == ConnectionState.CONNECTING
                    if (waking) phase else phase.copy(state = known)
                }
            }
        }

        override fun onServerKey(key: ByteArray): Int {
            post(session) {
                offeredKey = key
                active { it.copy(keyPrompt = KnownKeys.fingerprint(key)) }
            }
            return CueKeyVerdict.DEFER
        }

        override fun onSession(name: String, key: ByteArray, width: Int, height: Int) {
            post(session) { sessionStarted(name, key, width, height) }
        }

        override fun onLayout(
            displays: IntArray,
            densities: DoubleArray,
            framebufferWidth: Int,
            framebufferHeight: Int,
            current: Int,
            flags: Int,
        ) {
            val layout = RemoteLayout.unpack(displays, densities, framebufferWidth, framebufferHeight, current, flags)
            post(session) { laidOut(layout) }
        }

        override fun onFrameReady() = feed.pictureReady()

        override fun onCursor(id: Int, bgra: ByteArray, width: Int, height: Int, hotspotX: Int, hotspotY: Int) {
            val shape = PointerShape(bgra, width, height, hotspotX, hotspotY)
            feed.pointer { it.copy(shape = shape) }
        }

        override fun onCursorPosition(x: Int, y: Int) {
            feed.pointer { it.copy(x = x, y = y, positioned = true) }
        }

        override fun onStatus(code: Int) {
            when (code) {
                CueStatus.POINTER_HIDDEN -> feed.pointer { it.copy(hidden = true) }
                CueStatus.POINTER_SHOWN -> feed.pointer { it.copy(hidden = false) }
            }
        }

        override fun onKeyboard(source: String, secureInput: Boolean) = Unit

        override fun onQuality(quality: Int) = Unit

        override fun onBell() = Unit

        override fun onEnded(code: Int, message: String) {
            Log.i(TAG, "The session ended: $message ($code)")
            post(session) { finish(session, code) }
        }
    }

    private companion object {
        const val TAG = "CueScreen"
        const val NANOS_PER_MILLI = 1_000_000L
    }

    // A new password that could not be sealed also forgets the old one, which it replaces.
    private suspend fun sealNew(target: Target, password: ByteArray?): Sealing {
        val sealed = if (target.savePassword && password != null) settings.seal(password, target.account) else null
        val sealing = when {
            !target.savePassword || password == null -> Sealing.None
            sealed == null -> Sealing.Failed
            else -> Sealing.Sealed(sealed)
        }
        if (!target.savePassword || sealing == Sealing.Failed) settings.forgetPassword(target.account)
        return sealing
    }

    private sealed interface Sealing {
        data object None : Sealing
        data object Failed : Sealing
        data class Sealed(val secret: SealedSecret) : Sealing
    }
}
