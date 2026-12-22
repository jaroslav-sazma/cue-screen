package app.cue.screen.session

import app.cue.screen.core.CoreClient
import app.cue.screen.core.Frame

// A shape of the Mac's pointer: blue, green, red and straight alpha, in points.
class PointerShape(val bgra: ByteArray, val width: Int, val height: Int, val hotspotX: Int, val hotspotY: Int)

// The pointer as the Mac last reported it; its position is the hotspot's, in framebuffer pixels,
// unknown until the Mac first sends one.
data class PointerState(
    val shape: PointerShape? = null,
    val x: Int = 0,
    val y: Int = 0,
    val positioned: Boolean = false,
    val hidden: Boolean = false,
) {
    val visible: Boolean get() = shape != null && positioned && !hidden
}

// The picture of one session as the renderer reads it on its own thread. The core's thread tells
// it of a new picture and of the pointer, and it wakes the renderer that watches it; nothing
// waits for a renderer that is not there, which finds the latest picture whenever it comes.
class PictureFeed {

    fun interface Watcher {
        // `picture` for a new picture, otherwise only the pointer changed.
        fun changed(picture: Boolean)
    }

    @Volatile private var client: CoreClient? = null

    @Volatile private var watcher: Watcher? = null

    @Volatile var pointer: PointerState = PointerState()
        private set

    fun watch(watcher: Watcher?) {
        this.watcher = watcher
    }

    // See CueClient.withFrame; null without a client.
    fun <T> withFrame(dirty: IntArray, read: (Frame) -> T): T? = client?.withFrame(dirty, read)

    internal fun attach(client: CoreClient) {
        this.client = client
        watcher?.changed(true)
    }

    // Before the client is closed, so that the renderer no longer asks it.
    internal fun detach() {
        client = null
    }

    internal fun pictureReady() {
        watcher?.changed(true)
    }

    // From the core's thread, and from the main one as the input moves the pointer.
    internal fun pointer(change: (PointerState) -> PointerState) {
        synchronized(this) { pointer = change(pointer) }
        watcher?.changed(false)
    }

    internal fun pointerMoved(x: Int, y: Int) = pointer { it.copy(x = x, y = y, positioned = true) }
}
