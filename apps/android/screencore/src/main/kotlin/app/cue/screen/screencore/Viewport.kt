package app.cue.screen.screencore

import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min

// A rectangle of the view in its pixels, right and bottom exclusive.
data class ViewRect(val left: Double, val top: Double, val right: Double, val bottom: Double) {
    val width: Double get() = right - left
    val height: Double get() = bottom - top
    val centreX: Double get() = (left + right) / 2
    val centreY: Double get() = (top + bottom) / 2
    val isEmpty: Boolean get() = width <= 0 || height <= 0

    operator fun contains(point: Point): Boolean = point.x in left..<right && point.y in top..<bottom
}

data class Point(val x: Double, val y: Double)

// Where one remote display lies in the view: `scale` view pixels to a pixel of the display, its
// top left corner at `left`, `top`. Every change returns a new viewport clamped to `area`, the part
// of the view the picture is drawn in: along an axis the picture is larger than the area it never
// leaves a gap at either end, along one it fits in it stays centred. `bottomInset`, the height of
// whatever covers the bottom of the area, such as a keyboard, adds that much room to pan the
// picture up, so that its bottom can be lifted above the cover; the cover leaves the picture
// where it is, and once it goes, the picture drops back as far as it must.
@Suppress("TooManyFunctions") // the whole surface the session's view needs
@ConsistentCopyVisibility
data class Viewport private constructor(
    val area: ViewRect,
    val contentWidth: Int,
    val contentHeight: Int,
    val bottomInset: Double,
    private val placement: Placement,
) {
    // Unrounded, so that pans of less than a pixel add up at one to one.
    private data class Placement(val scale: Double, val left: Double, val top: Double)

    val scale: Double get() = placement.scale
    val left: Double get() = snapped(placement.left)
    val top: Double get() = snapped(placement.top)

    // The whole display in the area, as large as fits.
    val fitScale: Double = fitScale(area, contentWidth, contentHeight)
    val minScale: Double get() = fitScale
    val maxScale: Double get() = max(fitScale, MAX_SCALE)

    // Relative to the fit, 1 when the whole display shows.
    val zoom: Double get() = scale / fitScale
    val width: Double get() = contentWidth * scale
    val height: Double get() = contentHeight * scale
    val isEmpty: Boolean get() = contentWidth <= 0 || contentHeight <= 0 || area.isEmpty

    // What a rotation or a recreated screen keeps: the zoom and the display's point at the centre.
    val memory: Memory
        get() {
            val centre = toRemote(area.centreX, area.centreY)
            return Memory(contentWidth, contentHeight, zoom, centre.x, centre.y, oneToOne = scale == 1.0)
        }

    fun pannedBy(dx: Double, dy: Double): Viewport = moved(scale, placement.left + dx, placement.top + dy)

    // The display's point under the focus stays under it, as far as the clamping lets it.
    fun zoomedBy(factor: Double, focusX: Double, focusY: Double): Viewport {
        if (isEmpty || !factor.isFinite() || factor <= 0) return this
        val target = (scale * factor).coerceIn(minScale, maxScale)
        return scaledAround(target, focusX, focusY)
    }

    // At the end of a pinch, a scale close to one view pixel to a display pixel becomes exactly
    // that, where the picture is sharpest.
    fun settled(focusX: Double, focusY: Double): Viewport {
        val oneToOne = 1.0.coerceIn(minScale, maxScale)
        return if (scale != oneToOne && abs(scale / oneToOne - 1) <= ONE_TO_ONE_SNAP) {
            scaledAround(oneToOne, focusX, focusY)
        } else {
            this
        }
    }

    fun resized(area: ViewRect, bottomInset: Double = this.bottomInset): Viewport = restored(area, memory, bottomInset)

    // Another display, or the same one at another size, starts whole again.
    fun withContent(width: Int, height: Int): Viewport =
        if (width == contentWidth && height == contentHeight) this else fit(area, width, height, bottomInset)

    fun withBottomInset(inset: Double): Viewport = copy(bottomInset = max(0.0, inset)).clampedWith(scale)

    // In the display's pixels, unbounded: a point beside the picture lies outside the display.
    fun toRemote(x: Double, y: Double): Point = Point((x - left) / scale, (y - top) / scale)

    fun toView(x: Double, y: Double): Point = Point(left + x * scale, top + y * scale)

    // The part of the area the picture covers and nothing hides: above `bottomInset`.
    val shown: ViewRect
        get() = ViewRect(
            max(area.left, left),
            max(area.top, top),
            min(area.right, left + width),
            min(area.bottom - bottomInset, top + height),
        )

    // The display pixel under a touch at `x`, `y`; null beside the picture or outside the area,
    // where it is not drawn.
    fun remotePixel(x: Double, y: Double): Pair<Int, Int>? {
        val picture = ViewRect(0.0, 0.0, contentWidth.toDouble(), contentHeight.toDouble())
        val inside = Point(x, y) in area && toRemote(x, y) in picture
        return nearestRemotePixel(x, y)?.takeIf { inside }
    }

    // The display pixel nearest a touch at `x`, `y`, wherever it is.
    fun nearestRemotePixel(x: Double, y: Double): Pair<Int, Int>? {
        if (isEmpty) return null
        val point = toRemote(x, y)
        return pixel(point.x, contentWidth) to pixel(point.y, contentHeight)
    }

    private fun pixel(value: Double, extent: Int): Int =
        if (value.isFinite()) floor(value).coerceIn(0.0, extent - 1.0).toInt() else 0

    private fun scaledAround(target: Double, focusX: Double, focusY: Double): Viewport {
        val focus = toRemote(focusX, focusY)
        return moved(target, focusX - focus.x * target, focusY - focus.y * target)
    }

    private fun moved(scale: Double, left: Double, top: Double): Viewport {
        if (isEmpty || !listOf(scale, left, top).all(Double::isFinite)) return this
        return copy(placement = Placement(scale, left, top)).clampedWith(scale)
    }

    private fun clampedWith(scale: Double): Viewport {
        if (isEmpty) return this
        val x = clampAxis(placement.left, contentWidth * scale, area.left, area.right, 0.0)
        val y = clampAxis(placement.top, contentHeight * scale, area.top, area.bottom, bottomInset)
        return copy(placement = Placement(scale, x, y))
    }

    // One view pixel to a display pixel, the picture lands on whole pixels, or it would blur.
    private fun snapped(position: Double): Double = if (placement.scale == 1.0) floor(position + HALF) else position

    // `centreX`, `centreY` in the display's pixels; `oneToOne` for a view at exactly one view pixel
    // to a display pixel, which another area keeps where it can, rather than the zoom.
    data class Memory(
        val contentWidth: Int,
        val contentHeight: Int,
        val zoom: Double,
        val centreX: Double,
        val centreY: Double,
        val oneToOne: Boolean,
    )

    companion object {
        // View pixels to a display pixel at the closest zoom, unless the fit is closer still.
        const val MAX_SCALE = 4.0
        const val ONE_TO_ONE_SNAP = 0.06
        private const val HALF = 0.5

        fun fit(area: ViewRect, contentWidth: Int, contentHeight: Int, bottomInset: Double = 0.0): Viewport {
            val scale = fitScale(area, contentWidth, contentHeight)
            val placement = Placement(scale, area.left, area.top)
            return Viewport(area, contentWidth, contentHeight, max(0.0, bottomInset), placement).clampedWith(scale)
        }

        // The zoom and the centre of a memory for another display, or one of another size, are
        // meaningless: that one starts whole.
        fun restored(area: ViewRect, memory: Memory, bottomInset: Double = 0.0): Viewport {
            val fitted = fit(area, memory.contentWidth, memory.contentHeight, bottomInset)
            val finite = memory.zoom.isFinite() && memory.centreX.isFinite() && memory.centreY.isFinite()
            if (fitted.isEmpty || !finite) return fitted
            val scale = if (memory.oneToOne && 1.0 in fitted.minScale..fitted.maxScale) {
                1.0
            } else {
                (memory.zoom * fitted.fitScale).coerceIn(fitted.minScale, fitted.maxScale)
            }
            return fitted.moved(scale, area.centreX - memory.centreX * scale, area.centreY - memory.centreY * scale)
        }

        // The bottom inset of a cover whose top is at `coverTop` in the view, such as the keyboard
        // with the bar over it: the part of the area below that top, so that the picture's bottom
        // can rise exactly to it.
        fun coverInset(area: ViewRect, coverTop: Double): Double =
            if (coverTop.isFinite() && !area.isEmpty) (area.bottom - coverTop).coerceIn(0.0, area.height) else 0.0

        private fun fitScale(area: ViewRect, width: Int, height: Int): Double =
            if (width <= 0 || height <= 0 || area.isEmpty) 1.0 else min(area.width / width, area.height / height)

        // The start of a picture of `extent` along an axis whose area runs from `start` to `end`:
        // centred when it fits, never leaving a gap otherwise, and `extra` higher at most.
        private fun clampAxis(position: Double, extent: Double, start: Double, end: Double, extra: Double): Double {
            val room = end - start
            val high = if (extent <= room) start + (room - extent) / 2 else start
            val low = min(high, end - extra - extent)
            return position.coerceIn(low, high)
        }
    }
}
