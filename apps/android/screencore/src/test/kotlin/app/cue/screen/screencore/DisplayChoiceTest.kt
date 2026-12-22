package app.cue.screen.screencore

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class DisplayChoiceTest {

    private val main = display(id = 1, main = true, pixels = PixelRect(0, 0, 2940, 1846), density = 2.0)
    private val second = display(id = 7, main = false, pixels = PixelRect(2940, 0, 1920, 1080), density = 1.0)

    @Test
    fun `the display the Mac sends is shown, with its part of the framebuffer`() {
        val layout = layout(current = 7, main.copy(framebuffer = EMPTY), second.copy(framebuffer = FB_SECOND))
        assertEquals(7, DisplayChoice.shown(layout)?.id)
        assertEquals(FB_SECOND, DisplayChoice.source(layout, 1920, 1080))
    }

    @Test
    fun `with all displays in one framebuffer, the main one is shown`() {
        val layout = layout(
            current = null,
            main.copy(framebuffer = PixelRect(0, 0, 2940, 1846)),
            second.copy(framebuffer = PixelRect(2940, 0, 1920, 1080)),
        )
        assertEquals(1, DisplayChoice.shown(layout)?.id)
        assertEquals(PixelRect(0, 0, 2940, 1846), DisplayChoice.source(layout, 4860, 1846))
    }

    @Test
    fun `before a layout, or with an empty part, the whole framebuffer is drawn`() {
        assertEquals(PixelRect(0, 0, 800, 600), DisplayChoice.source(null, 800, 600))
        val unsent = layout(current = 9, main, second)
        assertNull(DisplayChoice.shown(unsent))
        assertEquals(PixelRect(0, 0, 800, 600), DisplayChoice.source(unsent, 800, 600))
    }

    @Test
    fun `a single display leaves nothing to choose`() {
        assertTrue(DisplayChoice.options(layout(current = 1, main.copy(framebuffer = FB_MAIN))).isEmpty())
        assertTrue(DisplayChoice.options(null).isEmpty())
        assertEquals(listOf(1, 7), DisplayChoice.options(layout(current = 1, main, second)).map { it.id })
    }

    @Test
    fun `a connection asks for the display chosen before, or the main one`() {
        assertEquals(DisplayRequest(CueDisplaySelection.MAIN), DisplayChoice.request(null))
        assertEquals(DisplayRequest(CueDisplaySelection.ONE, 7), DisplayChoice.request(7))
        assertNull(DisplayChoice.remembered(main), "the main display follows the Mac's main display")
        assertEquals(7, DisplayChoice.remembered(second))
    }

    @Test
    fun `a chosen display the Mac no longer has is gone`() {
        val layout = layout(current = 1, main)
        assertTrue(DisplayChoice.isGone(layout, 7))
        assertFalse(DisplayChoice.isGone(layout, 1))
        assertFalse(DisplayChoice.isGone(layout, null))
    }

    @Test
    fun `the pointer's shape in points covers its size times the density`() {
        val rect = RemoteCursor.placement(
            x = 3000,
            y = 400,
            source = FB_SECOND.copy(x = 2940),
            width = 17,
            height = 23,
            hotspotX = 4,
            hotspotY = 5,
            density = 2.0,
        )
        assertEquals(RemoteRect(52.0, 390.0, 34.0, 46.0), rect)
        assertEquals(RemoteRect(-4.0, -5.0, 17.0, 23.0), RemoteCursor.placement(0, 0, FB_MAIN, 17, 23, 4, 5, 0.0))
        assertNull(RemoteCursor.placement(0, 0, FB_MAIN, 0, 23, 0, 0, 1.0))
    }

    private fun display(id: Int, main: Boolean, pixels: PixelRect, density: Double) = RemoteDisplay(
        id = id,
        flags = if (main) 1 else 0,
        density = density,
        points = PixelRect(pixels.x, pixels.y, (pixels.width / density).toInt(), (pixels.height / density).toInt()),
        pixels = pixels,
        framebuffer = EMPTY,
    )

    private fun layout(current: Int?, vararg displays: RemoteDisplay) =
        RemoteLayout(displays.toList(), 0, 0, current, 0)

    private companion object {
        val EMPTY = PixelRect(0, 0, 0, 0)
        val FB_MAIN = PixelRect(0, 0, 2940, 1846)
        val FB_SECOND = PixelRect(0, 0, 1920, 1080)
    }
}
