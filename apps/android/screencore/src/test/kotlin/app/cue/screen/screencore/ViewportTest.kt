package app.cue.screen.screencore

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNotNull
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertSame
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

// A Mac's Retina display, 2940 × 1846 pixels, on a phone of 1280 × 2856 pixels.
class ViewportTest {

    private val portrait = ViewRect(0.0, 0.0, 1280.0, 2856.0)
    private val landscape = ViewRect(0.0, 0.0, 2856.0, 1280.0)

    @Test
    fun `the display starts whole and letterboxed in the middle`() {
        val viewport = Viewport.fit(portrait, WIDTH, HEIGHT)
        assertEquals(1280.0 / WIDTH, viewport.scale, EPSILON)
        assertEquals(1.0, viewport.zoom, EPSILON)
        assertEquals(0.0, viewport.left, EPSILON)
        assertEquals(1280.0, viewport.width, EPSILON)
        assertEquals((2856.0 - viewport.height) / 2, viewport.top, EPSILON)
    }

    @Test
    fun `the picture goes into the area, beside a camera cutout`() {
        val safe = ViewRect(136.0, 0.0, 2856.0, 1280.0)
        val viewport = Viewport.fit(safe, WIDTH, HEIGHT)
        assertEquals(1280.0 / HEIGHT, viewport.scale, EPSILON)
        assertEquals(0.0, viewport.top, EPSILON)
        assertEquals(136.0 + (2720.0 - viewport.width) / 2, viewport.left, EPSILON)
    }

    @Test
    fun `zoom stays between the fit and four view pixels to a display pixel`() {
        val fitted = Viewport.fit(portrait, WIDTH, HEIGHT)
        assertEquals(fitted.fitScale, fitted.zoomedBy(0.5, 640.0, 1428.0).scale, EPSILON)
        assertEquals(Viewport.MAX_SCALE, fitted.zoomedBy(100.0, 640.0, 1428.0).scale, EPSILON)
        assertSame(fitted, fitted.zoomedBy(Double.NaN, 0.0, 0.0))
        assertSame(fitted, fitted.zoomedBy(0.0, 0.0, 0.0))
    }

    @Test
    fun `a display smaller than a quarter of the view may not be shrunk below its fit`() {
        val tiny = Viewport.fit(portrait, 200, 100)
        assertEquals(6.4, tiny.scale, EPSILON)
        assertEquals(6.4, tiny.maxScale, EPSILON)
        assertEquals(6.4, tiny.zoomedBy(2.0, 0.0, 0.0).scale, EPSILON)
    }

    @Test
    fun `the point under the focus stays under it while zooming`() {
        val fitted = Viewport.fit(portrait, WIDTH, HEIGHT)
        val focus = Point(400.0, 1400.0)
        val before = fitted.toRemote(focus.x, focus.y)
        val zoomed = fitted.zoomedBy(4.0, focus.x, focus.y)
        val after = zoomed.toRemote(focus.x, focus.y)
        assertEquals(before.x, after.x, EPSILON)
        assertEquals(before.y, after.y, EPSILON)
    }

    @Test
    fun `a picture larger than the area never leaves a gap`() {
        val zoomed = Viewport.fit(portrait, WIDTH, HEIGHT).zoomedBy(4.0, 640.0, 1428.0)
        val right = zoomed.pannedBy(10_000.0, 0.0)
        assertEquals(0.0, right.left, EPSILON)
        val left = zoomed.pannedBy(-10_000.0, 0.0)
        assertEquals(1280.0, left.left + left.width, EPSILON)
    }

    @Test
    fun `along an axis it fits in, the picture stays centred`() {
        val zoomed = Viewport.fit(portrait, WIDTH, HEIGHT).zoomedBy(2.0, 640.0, 1428.0)
        assertTrue(zoomed.height < 2856.0)
        val moved = zoomed.pannedBy(0.0, 500.0)
        assertEquals((2856.0 - moved.height) / 2, moved.top, EPSILON)
        assertEquals((2856.0 - moved.height) / 2, zoomed.pannedBy(0.0, -500.0).top, EPSILON)
    }

    @Test
    fun `a bottom inset lets the bottom of the picture rise above it`() {
        val fitted = Viewport.fit(landscape, WIDTH, HEIGHT)
        assertEquals(0.0, fitted.pannedBy(0.0, -400.0).top, EPSILON)
        val covered = fitted.withBottomInset(400.0)
        val lifted = covered.pannedBy(0.0, -1000.0)
        assertEquals(1280.0 - 400.0, lifted.top + lifted.height, EPSILON)
        assertEquals(0.0, covered.pannedBy(0.0, 1000.0).top, EPSILON)
        assertEquals(0.0, lifted.withBottomInset(0.0).top, EPSILON, "the picture drops back when the cover goes")
    }

    @Test
    fun `a bottom inset leaves a picture that clears it where it is`() {
        val fitted = Viewport.fit(portrait, WIDTH, HEIGHT)
        val covered = fitted.withBottomInset(900.0)
        assertEquals(fitted.top, covered.top, EPSILON)
        assertEquals(fitted.top, covered.pannedBy(0.0, -2000.0).top, EPSILON)
        val deeper = fitted.withBottomInset(1400.0).pannedBy(0.0, -2000.0)
        assertEquals(2856.0 - 1400.0, deeper.top + deeper.height, EPSILON)
    }

    @Test
    fun `the keyboard's cover lets the picture rise exactly to its top`() {
        val area = ViewRect(0.0, 0.0, 2856.0, 1280.0 - 40.0)
        assertEquals(1240.0 - 700.0, Viewport.coverInset(area, 700.0))
        assertEquals(0.0, Viewport.coverInset(area, 1260.0), "below the area covers none of it")
        assertEquals(1240.0, Viewport.coverInset(area, -50.0), "at most the whole area")
        assertEquals(0.0, Viewport.coverInset(area, Double.NaN))
        val lifted = Viewport.fit(area, WIDTH, HEIGHT)
            .zoomedBy(2.0, 1428.0, 620.0)
            .withBottomInset(Viewport.coverInset(area, 700.0))
            .pannedBy(0.0, -100_000.0)
        assertEquals(700.0, lifted.top + lifted.height, EPSILON, "the picture's bottom at the cover's top")
        assertEquals(700.0, lifted.shown.bottom, EPSILON)
    }

    @Test
    fun `as the keyboard slides away the lifted picture follows it down and settles`() {
        val zoomed = Viewport.fit(landscape, WIDTH, HEIGHT).zoomedBy(2.0, 1428.0, 640.0)
        var viewport = zoomed.withBottomInset(800.0).pannedBy(0.0, -100_000.0)
        var bottom = viewport.top + viewport.height
        for (inset in listOf(600.0, 400.0, 200.0, 0.0)) {
            viewport = viewport.withBottomInset(inset)
            val next = viewport.top + viewport.height
            assertEquals(1280.0 - inset, next, EPSILON, "its bottom stays on the keyboard's top")
            assertTrue(next > bottom)
            bottom = next
        }
        assertEquals(1280.0, bottom, EPSILON, "no gap once the keyboard is gone")
        assertEquals(zoomed.scale, viewport.scale, EPSILON, "the zoom stays")
    }

    @Test
    fun `the keyboard coming up leaves the picture where it is`() {
        val zoomed = Viewport.fit(landscape, WIDTH, HEIGHT).zoomedBy(2.0, 1428.0, 640.0).pannedBy(0.0, -300.0)
        val covered = zoomed.withBottomInset(600.0)
        assertEquals(zoomed.top, covered.top, EPSILON)
        assertEquals(zoomed.left, covered.left, EPSILON)
    }

    @Test
    fun `a view point maps to a display pixel and back`() {
        val viewport = Viewport.fit(portrait, WIDTH, HEIGHT).zoomedBy(2.5, 300.0, 1500.0)
        val remote = viewport.toRemote(700.0, 1300.0)
        val view = viewport.toView(remote.x, remote.y)
        assertEquals(700.0, view.x, EPSILON)
        assertEquals(1300.0, view.y, EPSILON)
        val pixel = viewport.remotePixel(700.0, 1300.0)
        assertEquals(remote.x.toInt() to remote.y.toInt(), pixel)
    }

    @Test
    fun `a touch beside the picture is under no pixel, though one is nearest`() {
        val viewport = Viewport.fit(portrait, WIDTH, HEIGHT)
        assertEquals(0 to 0, viewport.remotePixel(0.0, viewport.top))
        assertNull(viewport.remotePixel(640.0, viewport.top - 1), "above the picture")
        assertNull(viewport.remotePixel(640.0, viewport.top + viewport.height), "below it")
        assertNull(viewport.remotePixel(-1.0, 1400.0), "outside the area")
        assertEquals(0 to 0, viewport.nearestRemotePixel(-50.0, 0.0))
        assertEquals(WIDTH - 1 to HEIGHT - 1, viewport.nearestRemotePixel(1280.0, 2856.0))
        assertNull(Viewport.fit(portrait, 0, 0).remotePixel(1.0, 1.0))
        assertNull(Viewport.fit(portrait, 0, 0).nearestRemotePixel(1.0, 1.0))
    }

    @Test
    fun `a zoomed picture is under a touch only in its area, not beside the cutout`() {
        val zoomed = Viewport.fit(ViewRect(100.0, 0.0, 1380.0, 2856.0), WIDTH, HEIGHT).zoomedBy(4.0, 740.0, 1428.0)
        assertTrue(zoomed.left < 100.0)
        assertNull(zoomed.remotePixel(50.0, 1428.0))
        assertNotNull(zoomed.remotePixel(100.0, 1428.0))
    }

    @Test
    fun `the part shown is the picture's, inside the area and above the cover`() {
        val viewport = Viewport.fit(portrait, WIDTH, HEIGHT)
        assertEquals(ViewRect(0.0, viewport.top, 1280.0, viewport.top + viewport.height), viewport.shown)
        val covered = viewport.zoomedBy(4.0, 640.0, 1428.0).withBottomInset(1000.0)
        assertEquals(ViewRect(0.0, 0.0, 1280.0, 1856.0), covered.shown)
    }

    @Test
    fun `a rotation keeps the point at the centre and the zoom relative to the fit`() {
        val zoomed = Viewport.fit(portrait, WIDTH, HEIGHT).zoomedBy(3.0, 300.0, 1300.0).pannedBy(-120.0, 0.0)
        val centre = zoomed.toRemote(portrait.centreX, portrait.centreY)
        val turned = zoomed.resized(landscape)
        assertEquals(zoomed.zoom, turned.zoom, EPSILON)
        val after = turned.toRemote(landscape.centreX, landscape.centreY)
        assertEquals(centre.x, after.x, EPSILON)
        assertEquals(centre.y, after.y, EPSILON)
    }

    @Test
    fun `a resize takes the cover's inset for the new size`() {
        val covered = Viewport.fit(portrait, WIDTH, HEIGHT).zoomedBy(2.0, 640.0, 1428.0).withBottomInset(1200.0)
        val turned = covered.resized(landscape, 500.0)
        assertEquals(500.0, turned.bottomInset)
        val lifted = turned.pannedBy(0.0, -100_000.0)
        assertEquals(1280.0 - 500.0, lifted.top + lifted.height, EPSILON, "its bottom on the cover's top")
        assertEquals(1200.0, covered.resized(landscape).bottomInset, "without one, the inset it had")
    }

    @Test
    fun `a rotation at the fit stays at the fit`() {
        val turned = Viewport.fit(portrait, WIDTH, HEIGHT).resized(landscape)
        assertEquals(Viewport.fit(landscape, WIDTH, HEIGHT), turned)
    }

    @Test
    fun `a memory restores the same display and starts another one whole`() {
        val zoomed = Viewport.fit(portrait, WIDTH, HEIGHT).zoomedBy(2.0, 200.0, 1000.0)
        assertEquals(zoomed, Viewport.restored(portrait, zoomed.memory))
        val other = zoomed.withContent(1920, 1080)
        assertEquals(Viewport.fit(portrait, 1920, 1080), other)
        assertSame(zoomed, zoomed.withContent(WIDTH, HEIGHT))
    }

    @Test
    fun `a pinch that ends close to one to one lands on it, on whole pixels`() {
        val fitted = Viewport.fit(portrait, WIDTH, HEIGHT)
        val near = fitted.zoomedBy(1.03 / fitted.scale, 640.0, 1428.3)
        assertEquals(1.03, near.scale, EPSILON)
        val settled = near.settled(640.0, 1428.3)
        assertEquals(1.0, settled.scale)
        assertEquals(Math.floor(settled.left), settled.left)
        assertEquals(Math.floor(settled.top), settled.top)
        val far = fitted.zoomedBy(1.2 / fitted.scale, 640.0, 1428.0)
        assertSame(far, far.settled(640.0, 1428.0))
    }

    @Test
    fun `slow pans at one to one add up, on whole pixels`() {
        val exact = oneToOne()
        val slow = (1..10).fold(exact) { viewport, _ -> viewport.pannedBy(0.3, 0.0) }
        assertEquals(exact.left + 3.0, slow.left, EPSILON)
        val steps = (1..10).runningFold(exact) { viewport, _ -> viewport.pannedBy(0.6, 0.0) }
        steps.zipWithNext { before, after -> assertTrue(after.left - before.left <= 1.0) }
        assertEquals(exact.left + 6.0, steps.last().left, EPSILON)
        for (viewport in listOf(slow, steps.last())) {
            assertEquals(Math.floor(viewport.left), viewport.left)
            val corner = viewport.toRemote(viewport.left, viewport.top)
            assertEquals(0.0, corner.x, EPSILON, "the painter's corner is the display's")
            assertEquals(0.0, corner.y, EPSILON)
            val back = viewport.toView(viewport.toRemote(700.3, 1300.7).x, viewport.toRemote(700.3, 1300.7).y)
            assertEquals(700.3, back.x, EPSILON)
            assertEquals(1300.7, back.y, EPSILON)
        }
    }

    @Test
    fun `a rotation keeps one to one where the other area allows it`() {
        val turned = oneToOne().pannedBy(-200.0, 0.0).resized(landscape)
        assertEquals(1.0, turned.scale)
        assertEquals(1.0, turned.resized(portrait).scale)
        val memory = Viewport.Memory(200, 100, zoom = 1.0, centreX = 100.0, centreY = 50.0, oneToOne = true)
        assertEquals(6.4, Viewport.restored(portrait, memory).scale, EPSILON, "below the fit, the zoom instead")
    }

    private fun oneToOne(): Viewport {
        val fitted = Viewport.fit(portrait, WIDTH, HEIGHT)
        val exact = fitted.zoomedBy(1.03 / fitted.scale, 640.0, 1428.3).settled(640.0, 1428.3)
        assertEquals(1.0, exact.scale)
        return exact
    }

    private companion object {
        const val WIDTH = 2940
        const val HEIGHT = 1846
        const val EPSILON = 1e-6
    }
}
