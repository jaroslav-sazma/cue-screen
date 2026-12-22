package app.cue.screen.render

import android.opengl.EGLSurface
import android.opengl.GLES30
import androidx.test.ext.junit.runners.AndroidJUnit4
import app.cue.screen.core.Frame
import app.cue.screen.screencore.PixelRect
import app.cue.screen.screencore.RemoteRect
import app.cue.screen.screencore.ViewRect
import app.cue.screen.screencore.Viewport
import app.cue.screen.session.PointerShape
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.abs

// The picture's upload and drawing on the device's GPU, into a pbuffer read back pixel by pixel:
// the Mac's blue, green, red and unused byte land as the colours they are, a rectangle that
// changed is copied out of the framebuffer's rows and nothing beside it, and the picture keeps to
// its area, black around it.
@RunWith(AndroidJUnit4::class)
class PicturePainterTest {

    private lateinit var egl: EglCore
    private lateinit var surface: EGLSurface
    private lateinit var painter: PicturePainter

    @Before
    fun setUp() {
        egl = EglCore()
        surface = egl.pbuffer(SIZE, SIZE)
        assertTrue(egl.makeCurrent(surface))
        painter = PicturePainter()
    }

    @After
    fun tearDown() {
        painter.release()
        egl.release(surface)
        egl.release()
    }

    @Test
    fun aWholePictureLandsPixelForPixelInItsOwnColours() {
        val picture = Picture(SIZE, SIZE) { x, y -> rgb(x * 16, y * 16, 0x80) }
        assertTrue(painter.upload(picture.frame(generation = 1)))
        draw(picture.width, picture.height)
        val pixels = read()
        for (y in 0 until SIZE) {
            for (x in 0 until SIZE) assertEquals("pixel $x, $y", rgb(x * 16, y * 16, 0x80), pixels.at(x, y))
        }
    }

    @Test
    fun aRectangleThatChangedIsCopiedOutOfTheFramebuffersRowsAndNothingElse() {
        // A stride wider than the rows, as GL_UNPACK_ROW_LENGTH must step over it.
        val picture = Picture(SIZE, SIZE, padding = 3) { _, _ -> BLACK }
        painter.upload(picture.frame(generation = 1))
        picture.fill { x, y -> if (x in 5..8 && y in 2..4) RED else GREEN }
        assertTrue(painter.upload(picture.frame(generation = 1, dirty = intArrayOf(5, 2, 4, 3))))
        draw(SIZE, SIZE)
        val pixels = read()
        for (y in 0 until SIZE) {
            for (x in 0 until SIZE) {
                val expected = if (x in 5..8 && y in 2..4) RED else BLACK
                assertEquals("pixel $x, $y", expected, pixels.at(x, y))
            }
        }
    }

    @Test
    fun aNewGenerationIsCopiedWholeWhateverItsRectangles() {
        val picture = Picture(SIZE, SIZE) { _, _ -> BLACK }
        painter.upload(picture.frame(generation = 1))
        picture.fill { _, _ -> BLUE }
        painter.upload(picture.frame(generation = 2, dirty = intArrayOf(0, 0, 1, 1)))
        draw(SIZE, SIZE)
        assertTrue(read().all { it == BLUE })
    }

    @Test
    fun aPictureThatDoesNotFillTheAreaIsLetterboxedInBlack() {
        val picture = Picture(SIZE / 2, SIZE / 4) { _, _ -> WHITE }
        painter.upload(picture.frame(generation = 1))
        draw(picture.width, picture.height)
        val pixels = read()
        for (y in 0 until SIZE) {
            val expected = if (y in SIZE / 4 until SIZE * 3 / 4) WHITE else BLACK
            for (x in 0 until SIZE) assertEquals("pixel $x, $y", expected, pixels.at(x, y))
        }
    }

    @Test
    fun nothingIsDrawnBesideTheArea() {
        val picture = Picture(SIZE, SIZE) { _, _ -> WHITE }
        painter.upload(picture.frame(generation = 1))
        val area = ViewRect(4.0, 0.0, SIZE.toDouble(), SIZE.toDouble())
        val viewport = Viewport.fit(area, SIZE, SIZE).zoomedBy(4.0, 8.0, 8.0)
        painter.draw(Scene(viewport, PixelRect(0, 0, SIZE, SIZE), 1.0), null, SIZE, SIZE)
        val pixels = read()
        for (y in 0 until SIZE) {
            for (x in 0 until SIZE) assertEquals("pixel $x, $y", if (x < 4) BLACK else WHITE, pixels.at(x, y))
        }
    }

    @Test
    fun shrunkBelowHalfFineLinesAverageToGreyInsteadOfAliasing() {
        val picture = Picture(SIZE * 4, SIZE * 4) { x, _ -> if (x % 2 == 0) WHITE else BLACK }
        painter.upload(picture.frame(generation = 1))
        draw(picture.width, picture.height)
        for (pixel in read()) {
            for (channel in listOf(pixel shr 16, pixel shr 8, pixel).map { it and 0xff }) {
                assertTrue("grey, not $channel", abs(channel - 0x80) <= GREY_TOLERANCE)
            }
        }
    }

    @Test
    fun thePointerIsBlendedOverThePictureWithStraightAlpha() {
        val picture = Picture(SIZE, SIZE) { _, _ -> BLACK }
        painter.upload(picture.frame(generation = 1))
        // Blue, green, red, alpha: red at half coverage.
        painter.pointer(PointerShape(byteArrayOf(0, 0, -1, -128), 1, 1, 0, 0))
        val viewport = Viewport.fit(ViewRect(0.0, 0.0, SIZE.toDouble(), SIZE.toDouble()), SIZE, SIZE)
        painter.draw(Scene(viewport, PixelRect(0, 0, SIZE, SIZE), 2.0), RemoteRect(2.0, 3.0, 2.0, 2.0), SIZE, SIZE)
        val pixels = read()
        val red = pixels.at(2, 3) shr 16 and 0xff
        assertTrue("half red, not $red", abs(red - 0x80) <= 2)
        assertEquals(BLACK, pixels.at(1, 3))
        assertEquals(BLACK, pixels.at(4, 5))
    }

    @Test
    fun thePointersFilteredEdgeKeepsNoDarkFringe() {
        val picture = Picture(SIZE, SIZE) { _, _ -> WHITE }
        painter.upload(picture.frame(generation = 1))
        // Opaque white beside fully transparent black, stretched so that filtering mixes them.
        painter.pointer(PointerShape(byteArrayOf(-1, -1, -1, -1, 0, 0, 0, 0), 2, 1, 0, 0))
        val viewport = Viewport.fit(ViewRect(0.0, 0.0, SIZE.toDouble(), SIZE.toDouble()), SIZE, SIZE)
        painter.draw(Scene(viewport, PixelRect(0, 0, SIZE, SIZE), 1.0), RemoteRect(0.0, 0.0, 16.0, 8.0), SIZE, SIZE)
        for (pixel in read()) {
            for (channel in listOf(pixel shr 16, pixel shr 8, pixel).map { it and 0xff }) {
                assertTrue("white, not $channel", channel >= 0xff - 2)
            }
        }
    }

    @Test
    fun thePointerIsDrawnOnlyOverThePicture() {
        // 16 × 8 view pixels from row 4 down, black above and below.
        val picture = Picture(SIZE / 2, SIZE / 4) { _, _ -> WHITE }
        painter.upload(picture.frame(generation = 1))
        painter.pointer(PointerShape(byteArrayOf(0, 0, -1, -1), 1, 1, 0, 0))
        val viewport = Viewport.fit(ViewRect(0.0, 0.0, SIZE.toDouble(), SIZE.toDouble()), picture.width, picture.height)
        val scene = Scene(viewport, PixelRect(0, 0, picture.width, picture.height), 1.0)
        painter.draw(scene, RemoteRect(0.0, -1.0, 1.0, 2.0), SIZE, SIZE)
        val pixels = read()
        assertEquals(BLACK, pixels.at(0, 2))
        assertEquals(BLACK, pixels.at(1, 3))
        assertEquals(RED, pixels.at(0, 4))
        assertEquals(RED, pixels.at(1, 5))
        assertEquals(WHITE, pixels.at(2, 4))
    }

    @Test
    fun aPictureLargerThanATextureIsRefused() {
        val picture = Picture(painter.maxTextureSize + 1, 1) { _, _ -> WHITE }
        assertFalse(painter.upload(picture.frame(generation = 1)))
        assertFalse(painter.hasPicture)
    }

    private fun draw(width: Int, height: Int) {
        val viewport = Viewport.fit(ViewRect(0.0, 0.0, SIZE.toDouble(), SIZE.toDouble()), width, height)
        painter.draw(Scene(viewport, PixelRect(0, 0, width, height), 1.0), null, SIZE, SIZE)
    }

    // Top row first, each pixel 0xRRGGBB.
    private fun read(): IntArray {
        val buffer = ByteBuffer.allocateDirect(SIZE * SIZE * 4).order(ByteOrder.nativeOrder())
        GLES30.glReadPixels(0, 0, SIZE, SIZE, GLES30.GL_RGBA, GLES30.GL_UNSIGNED_BYTE, buffer)
        assertEquals(GLES30.GL_NO_ERROR, GLES30.glGetError())
        return IntArray(SIZE * SIZE) { index ->
            val x = index % SIZE
            val row = SIZE - 1 - index / SIZE
            val at = (row * SIZE + x) * 4
            fun byte(offset: Int) = buffer.get(at + offset).toInt() and 0xff
            (byte(0) shl 16) or (byte(1) shl 8) or byte(2)
        }
    }

    private fun IntArray.at(x: Int, y: Int) = this[y * SIZE + x]

    // A framebuffer as the core holds it: blue, green, red and an unused byte, rows `stride` apart.
    private class Picture(val width: Int, val height: Int, padding: Int = 0, colour: (Int, Int) -> Int) {
        val stride = (width + padding) * 4
        val pixels: ByteBuffer = ByteBuffer.allocateDirect(stride * height)

        init {
            fill(colour)
        }

        fun fill(colour: (Int, Int) -> Int) {
            for (y in 0 until height) {
                for (x in 0 until width) {
                    val rgb = colour(x, y)
                    val at = y * stride + x * 4
                    pixels.put(at, rgb.toByte())
                    pixels.put(at + 1, (rgb shr 8).toByte())
                    pixels.put(at + 2, (rgb shr 16).toByte())
                    pixels.put(at + 3, 0x5a)
                }
            }
        }

        fun frame(generation: Long, dirty: IntArray = intArrayOf(0, 0, width, height)) =
            Frame(pixels.asReadOnlyBuffer(), width, height, stride, generation, dirty)
    }

    private companion object {
        const val SIZE = 16
        const val GREY_TOLERANCE = 12
        const val BLACK = 0x000000
        const val WHITE = 0xffffff
        const val RED = 0xff0000
        const val GREEN = 0x00ff00
        const val BLUE = 0x0000ff

        fun rgb(r: Int, g: Int, b: Int) = (r.coerceAtMost(0xff) shl 16) or (g.coerceAtMost(0xff) shl 8) or b
    }
}
