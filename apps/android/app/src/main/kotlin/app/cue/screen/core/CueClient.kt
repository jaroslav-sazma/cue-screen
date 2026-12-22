package app.cue.screen.core

import app.cue.screen.screencore.CueDisplaySelection
import app.cue.screen.screencore.CueResult
import java.nio.ByteBuffer
import java.util.concurrent.locks.ReentrantReadWriteLock
import kotlin.concurrent.read
import kotlin.concurrent.write

data class ConnectConfig(
    val host: String,
    val port: Int,
    val user: String,
    val session: Int,
    val quality: Int,
    val pinnedKey: ByteArray?,
    val display: Int = CueDisplaySelection.MAIN,
    val displayId: Int = 0,
) {
    override fun equals(other: Any?): Boolean = other is ConnectConfig && host == other.host &&
        port == other.port && user == other.user && session == other.session && quality == other.quality &&
        display == other.display && displayId == other.displayId && pinnedKey.contentEquals(other.pinnedKey)

    override fun hashCode(): Int = listOf(host, port, user, session, quality, display, displayId).hashCode()
}

// The pixels of the Mac's framebuffer, BGRX, read-only and valid only inside CueClient.withFrame.
class Frame(
    val pixels: ByteBuffer,
    val width: Int,
    val height: Int,
    val stride: Int,
    val generation: Long,
    // x, y, width, height of each rectangle that changed since the last frame.
    val dirty: IntArray,
)

// What the session needs of a connection, so that a test can stand in for the core.
@Suppress("TooManyFunctions") // the core's calls for one connection
interface CoreClient : AutoCloseable {

    fun trustKey(trust: Boolean): Int

    fun pause(): Int

    fun resume(): Int

    // A CueDisplaySelection, and the display that ONE names.
    fun selectDisplay(selection: Int, displayId: Int): Int

    fun disconnect()

    // The input calls; they send from the calling thread, which waits while the Mac does not read.
    fun key(keysym: Int, down: Boolean): Int

    fun pointer(x: Int, y: Int, buttons: Int): Int

    fun click(x: Int, y: Int, buttons: Int, clicks: Int): Int

    @Suppress("LongParameterList")
    fun scroll(dx: Int, dy: Int, x: Int, y: Int, phase: Int, momentum: Int, natural: Boolean): Int

    fun gestureSeries(begin: Boolean, series: Int, x: Int, y: Int): Int

    @Suppress("LongParameterList")
    fun gestureScroll(dx: Float, dy: Float, natural: Boolean, phase: Int, mask: Int, x: Int, y: Int): Int

    fun <T> withFrame(dirty: IntArray, read: (Frame) -> T): T?

    override fun close()
}

// Null for a configuration the core does not take; the password's array is all zeros once it
// returns.
fun interface CoreConnector {
    fun connect(config: ConnectConfig, password: ByteArray, listener: CueListener): CoreClient?
}

// One connection to a Mac. Its calls may come from any thread; each holds a read lock for the
// length of the native call, which `close` takes for writing only to retire the handle, so that no
// call uses a freed client and `close` waits for no callback. Never call `close` inside withFrame.
// The input calls send from the calling thread, so they belong off the main thread.
@Suppress("TooManyFunctions")
class CueClient private constructor(private var handle: Long) : CoreClient {

    private val lock = ReentrantReadWriteLock()

    private inline fun call(body: (Long) -> Int): Int = lock.read {
        if (handle == 0L) CueResult.NOT_CONNECTED else body(handle)
    }

    override fun trustKey(trust: Boolean): Int = call { CueCore.trustKey(it, trust) }

    override fun pause(): Int = call(CueCore::pause)

    override fun resume(): Int = call(CueCore::resume)

    override fun selectDisplay(selection: Int, displayId: Int): Int =
        call { CueCore.selectDisplay(it, selection, displayId) }

    fun setQuality(quality: Int): Int = call { CueCore.setQuality(it, quality) }

    fun refresh(): Int = call(CueCore::refresh)

    override fun key(keysym: Int, down: Boolean): Int = call { CueCore.key(it, keysym, down) }

    override fun pointer(x: Int, y: Int, buttons: Int): Int = call { CueCore.pointer(it, x, y, buttons) }

    override fun click(x: Int, y: Int, buttons: Int, clicks: Int): Int =
        call { CueCore.click(it, x, y, buttons, clicks) }

    override fun scroll(dx: Int, dy: Int, x: Int, y: Int, phase: Int, momentum: Int, natural: Boolean): Int =
        call { CueCore.scroll(it, dx, dy, x, y, phase, momentum, natural) }

    override fun gestureSeries(begin: Boolean, series: Int, x: Int, y: Int): Int =
        call { CueCore.gestureSeries(it, begin, series, x, y) }

    override fun gestureScroll(dx: Float, dy: Float, natural: Boolean, phase: Int, mask: Int, x: Int, y: Int): Int =
        call { CueCore.gestureScroll(it, dx, dy, natural, phase, mask, x, y) }

    override fun disconnect() {
        lock.read { if (handle != 0L) CueCore.disconnect(handle) }
    }

    // `read` sees the latest picture while the decoder waits for it to return; null without a
    // picture, or while another thread holds it. `dirty` is scratch space for as many rectangles
    // as it holds; more become their bounds.
    override fun <T> withFrame(dirty: IntArray, read: (Frame) -> T): T? = lock.read {
        val handle = handle
        if (handle == 0L) return null
        val info = LongArray(CueCore.FRAME_INFO_LEN)
        val pixels = CueCore.lockFrame(handle, info, dirty) ?: return null
        try {
            read(
                Frame(
                    pixels = pixels.asReadOnlyBuffer(),
                    width = info[CueCore.INFO_WIDTH].toInt(),
                    height = info[CueCore.INFO_HEIGHT].toInt(),
                    stride = info[CueCore.INFO_STRIDE].toInt(),
                    generation = info[CueCore.INFO_GENERATION],
                    dirty = dirty.copyOf(info[CueCore.INFO_DIRTY_COUNT].toInt() * CueCore.RECT_FIELDS),
                ),
            )
        } finally {
            CueCore.unlockFrame(handle)
        }
    }

    override fun close() {
        val retired = lock.write { handle.also { handle = 0L } }
        if (retired != 0L) CueCore.free(retired)
    }

    companion object {
        // Null for a configuration the core does not take, which ConnectRequest rules out. The
        // password's array is all zeros once this returns.
        fun connect(config: ConnectConfig, password: ByteArray, listener: CueListener): CueClient? = try {
            val handle = CueCore.create(
                config.host,
                config.port,
                config.user,
                password,
                config.session,
                config.quality,
                config.display,
                config.displayId,
                config.pinnedKey,
                listener,
            )
            if (handle == 0L) null else CueClient(handle)
        } finally {
            password.fill(0)
        }

        val connector = CoreConnector(::connect)

        val liveClients: Int get() = CueCore.liveClients()

        val abiVersion: Int get() = CueCore.abiVersion()
    }
}
