package app.cue.screen.screencore

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.assertThrows

class RemoteLayoutTest {

    @Test
    fun `unpacks the displays the core packed`() {
        val main = intArrayOf(-2, 0x01, 0, 0, 1470, 923, 0, 0, 2940, 1846, 0, 0, 2940, 1846)
        val second = intArrayOf(7, 0, 1470, 0, 1920, 1080, 2940, 0, 1920, 1080, 0, 0, 0, 0)
        val layout = RemoteLayout.unpack(main + second, doubleArrayOf(2.0, 1.0), 2940, 1846, -2, 0x10)
        assertEquals(2, layout.displays.size)
        val first = layout.displays[0]
        assertEquals(-2, first.id)
        assertTrue(first.isMain)
        assertEquals(PixelRect(0, 0, 1470, 923), first.points)
        assertEquals(PixelRect(0, 0, 2940, 1846), first.pixels)
        assertEquals(2.0, first.density)
        assertFalse(layout.displays[1].isMain)
        assertEquals(PixelRect(0, 0, 0, 0), layout.displays[1].framebuffer)
        assertEquals(-2, layout.current)
        assertTrue(layout.isLoginWindow)
    }

    @Test
    fun `all displays at once have no current one`() {
        val layout = RemoteLayout.unpack(IntArray(0), DoubleArray(0), 0, 0, CueAbi.ALL_DISPLAYS, 0)
        assertNull(layout.current)
        assertThrows<IllegalArgumentException> {
            RemoteLayout.unpack(IntArray(3), DoubleArray(1), 0, 0, 0, 0)
        }
    }
}
