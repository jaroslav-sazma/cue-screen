package app.cue.screen.render

import android.opengl.EGLSurface
import android.os.Handler
import android.os.HandlerThread
import android.os.Process
import android.os.Trace
import android.util.Log
import android.view.Choreographer
import android.view.Surface
import app.cue.screen.screencore.RemoteCursor
import app.cue.screen.session.PictureFeed
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

// Draws a session's picture into a SurfaceView's surface on a thread of its own, with a context
// that lives as long as the renderer and survives the surface's coming and going. It draws only
// when asked: a new picture from the core, a change of the pointer or of the scene asks for one
// frame at the display's next vsync through the Choreographer, and nothing runs while nothing
// changes. Each frame copies what changed since the last one under the core's frame lock, held
// only for that copy. The trace sections Cue:upload and Cue:draw time a frame for a profiler.
@Suppress("TooManyFunctions") // the surface's life, the scheduling of frames and the frame itself
internal class PictureRenderer(
    private val onTooLarge: (width: Int, height: Int, limit: Int) -> Unit,
    private val onUnavailable: () -> Unit,
) {

    private class Gl(val core: EglCore, val painter: PicturePainter)

    private val thread = HandlerThread("CueRender", Process.THREAD_PRIORITY_DISPLAY).apply { start() }
    private val handler = Handler(thread.looper)

    @Volatile private var scene: Scene? = null
    private val requested = AtomicBoolean(false)
    private val pictureWaiting = AtomicBoolean(true)

    // The render thread's own.
    private var gl: Gl? = null
    private var surface: Surface? = null
    private var window: EGLSurface? = null
    private var width = 0
    private var height = 0
    private var feed: PictureFeed? = null
    private var callbackPosted = false
    private var choreographer: Choreographer? = null
    private val dirty = IntArray(DIRTY_RECTS * RECT_FIELDS)
    private var tooLarge = false
    private var unavailable = false
    private var frames = 0L
    private var uploads = 0L

    private val watcher = PictureFeed.Watcher { picture ->
        if (picture) pictureWaiting.set(true)
        request()
    }

    private val frame = Choreographer.FrameCallback {
        callbackPosted = false
        requested.set(false)
        draw()
    }

    fun show(feed: PictureFeed?) {
        handler.post {
            if (feed === this.feed) return@post
            this.feed?.watch(null)
            this.feed = feed
            gl?.let { if (it.core.makeCurrent()) it.painter.forget() }
            tooLarge = false
            pictureWaiting.set(true)
            feed?.watch(watcher)
            schedule()
        }
    }

    fun show(scene: Scene) {
        this.scene = scene
        request()
    }

    fun attach(surface: Surface) {
        handler.post {
            detachWindow()
            this.surface = surface
            val gl = gl ?: start() ?: return@post
            window = gl.core.window(surface)
            if (window == null) Log.w(TAG, "The picture's surface could not be used")
            schedule()
        }
    }

    fun resize(width: Int, height: Int) {
        handler.post {
            this.width = width
            this.height = height
            schedule()
        }
    }

    // The surface is gone once SurfaceHolder.Callback.surfaceDestroyed returns, so this waits for
    // the render thread to let go of it; a frame in progress is short, the wait bounded anyway.
    fun detach() {
        val done = CountDownLatch(1)
        val posted = handler.post {
            detachWindow()
            surface = null
            Log.d(TAG, "The renderer has drawn $frames frames so far, $uploads with a new picture")
            done.countDown()
        }
        // A renderer already released has let go of everything, and its thread runs no more.
        if (!posted) return
        if (!done.await(DETACH_WAIT_SECONDS, TimeUnit.SECONDS)) Log.w(TAG, "The renderer did not let go of its surface")
    }

    fun release() {
        handler.post {
            feed?.watch(null)
            feed = null
            detachWindow()
            choreographer?.removeFrameCallback(frame)
            gl?.let {
                it.core.makeCurrent()
                it.painter.release()
                it.core.release()
            }
            gl = null
            thread.quitSafely()
        }
    }

    private fun request() {
        if (requested.compareAndSet(false, true)) handler.post(::schedule)
    }

    private fun schedule() {
        if (callbackPosted || window == null) return
        val choreographer = choreographer ?: Choreographer.getInstance().also { choreographer = it }
        callbackPosted = true
        choreographer.postFrameCallback(frame)
    }

    private fun start(): Gl? = try {
        val core = EglCore()
        Gl(core, PicturePainter()).also { gl = it }
    } catch (failure: IllegalStateException) {
        Log.e(TAG, "OpenGL ES 3 is not available: ${failure.message}")
        if (!unavailable) {
            unavailable = true
            onUnavailable()
        }
        null
    }

    private fun detachWindow() {
        val window = window ?: return
        this.window = null
        gl?.core?.release(window)
    }

    private fun draw() {
        val gl = gl
        val window = window?.takeIf { width > 0 && height > 0 }
        if (gl == null || window == null) return
        if (!gl.core.makeCurrent(window)) {
            if (gl.core.lost()) restart()
            return
        }
        val feed = feed
        if (feed != null && pictureWaiting.getAndSet(false)) upload(feed, gl.painter)
        val scene = scene
        val pointer = feed?.pointer
        val shape = pointer?.shape
        val cursor = if (scene != null && shape != null && pointer.visible) {
            gl.painter.pointer(shape)
            RemoteCursor.placement(
                pointer.x, pointer.y, scene.source, shape.width, shape.height, shape.hotspotX, shape.hotspotY,
                scene.density,
            )
        } else {
            null
        }
        Trace.beginSection("Cue:draw")
        try {
            gl.painter.draw(scene, cursor, width, height)
            if (!gl.core.swap(window)) restart()
        } finally {
            Trace.endSection()
        }
        frames++
    }

    private fun upload(feed: PictureFeed, painter: PicturePainter) {
        Trace.beginSection("Cue:upload")
        try {
            val large = feed.withFrame(dirty) { frame ->
                if (painter.upload(frame)) null else Triple(frame.width, frame.height, painter.maxTextureSize)
            }
            uploads++
            if (large != null && !tooLarge) {
                tooLarge = true
                Log.w(TAG, "The picture, ${large.first}×${large.second}, is larger than ${large.third} pixels")
                onTooLarge(large.first, large.second, large.third)
            }
        } finally {
            Trace.endSection()
        }
    }

    // A context lost with the GPU's reset takes every texture with it: the next frame starts over.
    private fun restart() {
        Log.w(TAG, "The picture's OpenGL context was lost")
        gl?.let { lost ->
            window?.let(lost.core::release)
            lost.core.release()
        }
        window = null
        gl = null
        val gl = start() ?: return
        window = surface?.let(gl.core::window)
        pictureWaiting.set(true)
        request()
    }

    private companion object {
        const val TAG = "CueScreen"
        const val DIRTY_RECTS = 64
        const val RECT_FIELDS = 4
        const val DETACH_WAIT_SECONDS = 2L
    }
}
