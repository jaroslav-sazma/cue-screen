package app.cue.screen.ui

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.PixelFormat
import android.os.SystemClock
import android.view.Choreographer
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.ViewConfiguration
import android.view.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.viewinterop.AndroidView
import app.cue.screen.designsystem.Spacing
import app.cue.screen.render.PictureRenderer
import app.cue.screen.render.Scene
import app.cue.screen.screencore.EdgePan
import app.cue.screen.screencore.Gesture
import app.cue.screen.screencore.GestureConfig
import app.cue.screen.screencore.InputCommand
import app.cue.screen.screencore.PixelRect
import app.cue.screen.screencore.Point
import app.cue.screen.screencore.RemoteInput
import app.cue.screen.screencore.RemoteMapping
import app.cue.screen.screencore.TouchEvent
import app.cue.screen.screencore.TouchGestures
import app.cue.screen.screencore.TouchPointer
import app.cue.screen.screencore.ViewRect
import app.cue.screen.screencore.Viewport
import app.cue.screen.session.PictureFeed
import kotlin.math.min

// The zoom, whether it is one to one, and the point at the centre, which a recreated activity
// takes up again.
class ViewportMemory(var memory: Viewport.Memory? = null) {
    companion object {
        val Saver = listSaver<ViewportMemory, Any>(
            save = { state ->
                state.memory?.run { listOf(contentWidth, contentHeight, zoom, centreX, centreY, oneToOne) }.orEmpty()
            },
            restore = { saved ->
                val memory = if (saved.size == MEMORY_FIELDS) {
                    Viewport.Memory(
                        contentWidth = saved[WIDTH] as Int,
                        contentHeight = saved[HEIGHT] as Int,
                        zoom = saved[ZOOM] as Double,
                        centreX = saved[CENTRE_X] as Double,
                        centreY = saved[CENTRE_Y] as Double,
                        oneToOne = saved[ONE_TO_ONE] as Boolean,
                    )
                } else {
                    null
                }
                ViewportMemory(memory)
            },
        )
        private const val MEMORY_FIELDS = 6
        private const val WIDTH = 0
        private const val HEIGHT = 1
        private const val ZOOM = 2
        private const val CENTRE_X = 3
        private const val CENTRE_Y = 4
        private const val ONE_TO_ONE = 5
    }
}

data class TooLarge(val width: Int, val height: Int, val limit: Int)

// The Mac's display, drawn by the renderer into a SurfaceView's own surface, which the window
// composites under the controls; black around it and beside the camera's cutout. The gestures on
// it that go to the Mac reach `onInput`. The keyboard covers the picture rather than shrinking it:
// above `coverTop` the picture may be lifted until all of it shows.
@Composable
fun SessionPicture(
    feed: PictureFeed?,
    source: PixelRect,
    density: Double,
    coverTop: Float?,
    onTooLarge: (TooLarge) -> Unit,
    onUnavailable: () -> Unit,
    onInput: (List<InputCommand>) -> Unit,
    modifier: Modifier = Modifier,
) {
    val memory = rememberSaveable(saver = ViewportMemory.Saver) { ViewportMemory() }
    AndroidView(
        factory = { context -> SessionSurfaceView(context, memory) },
        update = { view ->
            view.onTooLarge = onTooLarge
            view.onUnavailable = onUnavailable
            view.onInput = onInput
            view.show(feed, source, density)
            view.coverTop = coverTop
        },
        onRelease = SessionSurfaceView::release,
        modifier = modifier.fillMaxSize(),
    )
}

// The picture's view: its surface, the viewport, and the touch, which TouchGestures reads and
// RemoteInput turns into the Mac's input. The viewport keeps to the part of the view beside the
// display's cutout. The system keeps the edges it swipes from: a swipe there never pans the
// picture, and one the system takes for its back gesture reaches the view as a cancelled touch,
// which puts the picture back and sends no click. Two timers of the gestures
// run on the view's handler, and frames of the Choreographer step a fling's momentum and move the
// picture under a drag that nears its edge, only while they last.
@SuppressLint("ViewConstructor")
@Suppress("TooManyFunctions") // a SurfaceView's callbacks, the touch and the viewport
internal class SessionSurfaceView(context: Context, private val memory: ViewportMemory) :
    SurfaceView(context),
    SurfaceHolder.Callback {

    var onTooLarge: ((TooLarge) -> Unit)? = null
    var onUnavailable: (() -> Unit)? = null
    var onInput: ((List<InputCommand>) -> Unit)? = null

    // The top of what covers the bottom of the window, the keyboard with the special keys' bar
    // over it, in the window's pixels: the picture may be lifted until its bottom is there.
    var coverTop: Float? = null
        set(value) {
            if (field == value) return
            field = value
            cover()
        }

    private val renderer = PictureRenderer(
        onTooLarge = { width, height, limit -> post { onTooLarge?.invoke(TooLarge(width, height, limit)) } },
        onUnavailable = { post { onUnavailable?.invoke() } },
    )
    private val gestures = TouchGestures(gestureConfig(context))
    private var remote = RemoteInput()
    private var feed: PictureFeed? = null
    private var source = PixelRect(0, 0, 0, 0)
    private var density = 1.0
    private var area: ViewRect? = null
    private var viewport: Viewport? = null
    private var bottomInset = 0.0
    private val location = IntArray(2)

    // The viewport as the fingers came down, which a cancelled touch goes back to.
    private var touchStart: Viewport? = null

    // Where a drag's finger is, the last frame that moved the picture under it, and whether the
    // picture could go no further at the last.
    private var dragAt: Point? = null
    private var edgeFrame = 0L
    private var edgeStuck = false
    private val edgeZone = Spacing.edgePan.value.toDouble() * resources.displayMetrics.density
    private val timer = Runnable { handle(gestures.onTime(SystemClock.uptimeMillis()), SystemClock.uptimeMillis()) }
    private val frame = Choreographer.FrameCallback(::onFrame)
    private var framePosted = false

    init {
        holder.setFormat(PixelFormat.RGBX_8888)
        holder.addCallback(this)
    }

    // An empty source, as of a session away, keeps the viewport of the last one. Another
    // connection starts with nothing held on the Mac.
    fun show(feed: PictureFeed?, source: PixelRect, density: Double) {
        renderer.show(feed)
        if (feed !== this.feed) {
            this.feed = feed
            remote = RemoteInput()
            dragAt = null
        }
        this.density = density
        if (!source.isEmpty && source != this.source) {
            this.source = source
            viewport = viewport?.withContent(source.width, source.height) ?: placed()
        }
        publish()
    }

    // Nothing stays held on the Mac once the picture goes.
    fun release() {
        removeCallbacks(timer)
        stopFrames()
        dragAt = null
        send(remote.releaseAll())
        renderer.release()
    }

    override fun surfaceCreated(holder: SurfaceHolder) = renderer.attach(holder.surface)

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) =
        renderer.resize(width, height)

    override fun surfaceDestroyed(holder: SurfaceHolder) = renderer.detach()

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        super.onLayout(changed, left, top, right, bottom)
        fitToWindow()
    }

    override fun onApplyWindowInsets(insets: WindowInsets): WindowInsets {
        post(::fitToWindow)
        return super.onApplyWindowInsets(insets)
    }

    // A tap goes to the Mac rather than to performClick: the picture has no click of its own.
    // Each sample a move batches goes to the gestures, so that a fling's speed is measured right.
    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(event: MotionEvent): Boolean {
        val changed = event.getPointerId(event.actionIndex)
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN ->
                feed(TouchEvent(TouchEvent.Kind.DOWN, event.eventTime, pointers(event), changed))
            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP ->
                feed(TouchEvent(TouchEvent.Kind.UP, event.eventTime, pointers(event), changed))
            MotionEvent.ACTION_MOVE -> {
                for (sample in 0 until event.historySize) {
                    val time = event.getHistoricalEventTime(sample)
                    feed(TouchEvent(TouchEvent.Kind.MOVE, time, pointers(event, sample)))
                }
                feed(TouchEvent(TouchEvent.Kind.MOVE, event.eventTime, pointers(event)))
            }
            MotionEvent.ACTION_CANCEL -> feed(TouchEvent(TouchEvent.Kind.CANCEL, event.eventTime, emptyList()))
        }
        return true
    }

    private fun feed(event: TouchEvent) = handle(gestures.onEvent(event), event.time)

    // Each gesture goes to the Mac through the viewport as the ones before it left it.
    private fun handle(found: List<Gesture>, time: Long) {
        var moved = viewport
        val commands = mutableListOf<InputCommand>()
        for (gesture in found) {
            when (gesture) {
                Gesture.Touched -> touchStart = viewport
                is Gesture.Pan -> moved = moved?.pannedBy(gesture.dx, gesture.dy)
                is Gesture.Zoom -> moved = moved?.zoomedBy(gesture.factor, gesture.focusX, gesture.focusY)
                is Gesture.Settle -> moved = moved?.settled(gesture.focusX, gesture.focusY)
                Gesture.Restore -> moved = touchStart?.takeIf { it.sameFrame(moved) } ?: moved
                else -> Unit
            }
            commands += remote.handle(gesture, mapping(moved), time)
            followDrag(gesture)
        }
        if (moved != viewport) {
            viewport = moved
            publish()
        }
        send(commands)
        removeCallbacks(timer)
        gestures.deadline?.let { postDelayed(timer, (it - SystemClock.uptimeMillis()).coerceAtLeast(0)) }
        requestFrames()
    }

    // Only a drag the Mac holds the button for, not a long press beside the picture.
    private fun followDrag(gesture: Gesture) {
        when (gesture) {
            is Gesture.DragStart -> if (remote.isDragging) {
                performHapticFeedback(HapticFeedbackConstants.DRAG_START)
                dragAt = Point(gesture.x, gesture.y)
                edgeStuck = false
            }
            is Gesture.DragMove -> if (dragAt != null) {
                dragAt = Point(gesture.x, gesture.y)
                edgeStuck = false
            }
            Gesture.DragEnd -> dragAt = null
            else -> Unit
        }
    }

    private fun send(commands: List<InputCommand>) {
        if (commands.isNotEmpty()) onInput?.invoke(commands)
    }

    private fun mapping(viewport: Viewport?): RemoteMapping? =
        viewport?.takeUnless { source.isEmpty }?.let { RemoteMapping(it, source, density) }

    private fun requestFrames() {
        if (framePosted || (!remote.isCoasting && edgeVelocity() == null)) return
        framePosted = true
        Choreographer.getInstance().postFrameCallback(frame)
    }

    private fun stopFrames() {
        if (!framePosted) return
        framePosted = false
        Choreographer.getInstance().removeFrameCallback(frame)
    }

    private fun onFrame(frameTimeNanos: Long) {
        framePosted = false
        val time = frameTimeNanos / NANOS_PER_MILLI
        val commands = remote.frame(time).toMutableList()
        commands += edgePan(time)
        send(commands)
        requestFrames()
    }

    // The picture moves by the time since the last frame, at most a few frames' worth after a
    // pause, until it can go no further that way or the finger moves on. The edges are those of
    // the part of the picture shown, above whatever covers the bottom.
    private fun edgePan(time: Long): List<InputCommand> {
        val finger = dragAt
        val velocity = edgeVelocity()
        val elapsed = if (edgeFrame == 0L || velocity == null) 0L else (time - edgeFrame).coerceIn(0, MAX_FRAME_GAP)
        edgeFrame = if (velocity == null) 0L else time
        if (finger == null || velocity == null || elapsed == 0L) return emptyList()
        val seconds = elapsed / MILLIS_PER_SECOND
        val moved = viewport?.pannedBy(velocity.x * seconds, velocity.y * seconds)?.takeUnless { it == viewport }
        if (moved == null) {
            edgeStuck = true
            edgeFrame = 0L
        } else {
            viewport = moved
            publish()
        }
        return moved?.let { remote.handle(Gesture.DragMove(finger.x, finger.y), mapping(it), time) }.orEmpty()
    }

    private fun edgeVelocity(): Point? {
        val finger = dragAt
        val viewport = viewport
        if (finger == null || viewport == null || edgeStuck) return null
        val speed = min(viewport.area.width, viewport.area.height) * EDGE_PAN_RATE
        return EdgePan.velocity(finger.x, finger.y, viewport.shown, edgeZone, speed)
            .takeUnless { it.x == 0.0 && it.y == 0.0 }
    }

    // The window fills the screen, so its insets are the view's.
    private fun fitToWindow() {
        val insets = rootWindowInsets ?: return
        val cutout = insets.getInsets(WindowInsets.Type.displayCutout())
        val edges = insets.getInsets(WindowInsets.Type.systemGestures())
        gestures.ownArea = ViewRect(
            edges.left.toDouble(),
            edges.top.toDouble(),
            (width - edges.right).toDouble(),
            (height - edges.bottom).toDouble(),
        )
        val area = ViewRect(
            cutout.left.toDouble(),
            cutout.top.toDouble(),
            (width - cutout.right).toDouble(),
            (height - cutout.bottom).toDouble(),
        )
        if (area == this.area) return
        this.area = area
        bottomInset = coveredInset()
        viewport = viewport?.resized(area, bottomInset) ?: placed()
        publish()
    }

    private fun cover() {
        val inset = coveredInset()
        if (inset == bottomInset) return
        bottomInset = inset
        viewport = viewport?.withBottomInset(inset)
        publish()
    }

    private fun coveredInset(): Double {
        val top = coverTop
        val area = area
        if (top == null || area == null) return 0.0
        getLocationInWindow(location)
        return Viewport.coverInset(area, (top - location[1]).toDouble())
    }

    // The memory of a recreated activity for the same display, or the whole display.
    private fun placed(): Viewport? {
        val area = area
        if (area == null || source.isEmpty) return null
        val remembered = memory.memory?.takeIf { it.contentWidth == source.width && it.contentHeight == source.height }
        return remembered?.let { Viewport.restored(area, it, bottomInset) }
            ?: Viewport.fit(area, source.width, source.height, bottomInset)
    }

    private fun publish() {
        val viewport = viewport ?: return
        memory.memory = viewport.memory
        renderer.show(Scene(viewport, source, density))
    }

    private companion object {
        const val NANOS_PER_MILLI = 1_000_000L
        const val MILLIS_PER_SECOND = 1000.0
        const val MAX_FRAME_GAP = 50L

        // At the very edge the picture moves by the area's smaller side in a second.
        const val EDGE_PAN_RATE = 1.0
    }
}

private fun pointers(event: MotionEvent, sample: Int? = null): List<TouchPointer> = (0 until event.pointerCount).map {
    val x = if (sample == null) event.getX(it) else event.getHistoricalX(it, sample)
    val y = if (sample == null) event.getY(it) else event.getHistoricalY(it, sample)
    TouchPointer(event.getPointerId(it), x.toDouble(), y.toDouble())
}

private fun Viewport.sameFrame(other: Viewport?): Boolean =
    other != null && area == other.area && contentWidth == other.contentWidth && contentHeight == other.contentHeight

private fun gestureConfig(context: Context): GestureConfig {
    val configuration = ViewConfiguration.get(context)
    return GestureConfig(
        touchSlop = configuration.scaledTouchSlop.toDouble(),
        longPressTimeout = ViewConfiguration.getLongPressTimeout().toLong(),
        doubleTapTimeout = ViewConfiguration.getDoubleTapTimeout().toLong(),
        swipeDistance = Spacing.swipe.value.toDouble() * context.resources.displayMetrics.density,
        minFlingVelocity = configuration.scaledMinimumFlingVelocity.toDouble(),
        maxFlingVelocity = configuration.scaledMaximumFlingVelocity.toDouble(),
    )
}
