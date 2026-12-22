package app.cue.screen.core

import java.nio.ByteBuffer

// The native methods of the Rust core, core/crates/ffi/src/android.rs. A handle is 0 or a live
// client; only CueClient holds one, and its lock keeps a handle from being used while it is freed.
// Unsigned values of the core travel bit for bit in an Int; the codes are those of
// app.cue.screen.screencore's CoreCodes.
@Suppress("TooManyFunctions", "LongParameterList")
internal object CueCore {

    init {
        System.loadLibrary("cue_ffi")
    }

    @JvmStatic external fun abiVersion(): Int

    @JvmStatic external fun liveClients(): Int

    // 0 for a configuration the core does not take. The core copies the password and overwrites
    // the array with zeros before it returns, whatever it returns.
    @JvmStatic external fun create(
        host: String,
        port: Int,
        user: String,
        password: ByteArray,
        session: Int,
        quality: Int,
        display: Int,
        displayId: Int,
        pinnedKey: ByteArray?,
        listener: CueListener,
    ): Long

    @JvmStatic external fun trustKey(handle: Long, trust: Boolean): Int

    @JvmStatic external fun pause(handle: Long): Int

    @JvmStatic external fun resume(handle: Long): Int

    @JvmStatic external fun selectDisplay(handle: Long, selection: Int, displayId: Int): Int

    @JvmStatic external fun setQuality(handle: Long, quality: Int): Int

    @JvmStatic external fun refresh(handle: Long): Int

    @JvmStatic external fun disconnect(handle: Long)

    // No callback comes once it returns; one in flight on another thread is waited for.
    @JvmStatic external fun free(handle: Long)

    // The buffer is the core's own memory, valid only until unlockFrame. `info` receives width,
    // height, stride, generation and how many rectangles `dirty` received, x, y, width, height
    // each; more than fit become their bounds.
    @JvmStatic external fun lockFrame(handle: Long, info: LongArray, dirty: IntArray): ByteBuffer?

    @JvmStatic external fun unlockFrame(handle: Long)

    @JvmStatic external fun key(handle: Long, keysym: Int, down: Boolean): Int

    @JvmStatic external fun pointer(handle: Long, x: Int, y: Int, buttons: Int): Int

    @JvmStatic external fun click(handle: Long, x: Int, y: Int, buttons: Int, clicks: Int): Int

    @JvmStatic external fun scroll(
        handle: Long,
        dx: Int,
        dy: Int,
        x: Int,
        y: Int,
        phase: Int,
        momentum: Int,
        natural: Boolean,
    ): Int

    @JvmStatic external fun gestureSeries(handle: Long, begin: Boolean, series: Int, x: Int, y: Int): Int

    @JvmStatic external fun gestureScroll(
        handle: Long,
        dx: Float,
        dy: Float,
        natural: Boolean,
        phase: Int,
        mask: Int,
        x: Int,
        y: Int,
    ): Int

    // The layout of lockFrame's `info` and `dirty`: core/crates/ffi/src/pack.rs.
    const val FRAME_INFO_LEN = 5
    const val INFO_WIDTH = 0
    const val INFO_HEIGHT = 1
    const val INFO_STRIDE = 2
    const val INFO_GENERATION = 3
    const val INFO_DIRTY_COUNT = 4
    const val RECT_FIELDS = 4
}
