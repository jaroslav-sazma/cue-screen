package app.cue.screen.render

import android.opengl.GLES30
import app.cue.screen.core.Frame
import app.cue.screen.screencore.PixelRect
import app.cue.screen.screencore.RemoteRect
import app.cue.screen.screencore.Viewport
import app.cue.screen.session.PointerShape
import java.nio.ByteBuffer
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min

// What the renderer draws: where the display goes in the view, which part of the framebuffer the
// display is, and its pixels per point, by which the pointer's shape grows.
data class Scene(val viewport: Viewport, val source: PixelRect, val density: Double)

// The picture's GL objects on the current context, used on one thread. The framebuffer lives in
// one texture of its size, into which only what changed is copied, row by row straight out of the
// core's buffer: GL_UNPACK_ROW_LENGTH strides over the framebuffer's rows, so a rectangle needs no
// copy of its own. The Mac's pixels are blue, green, red and an unused byte, read as RGBA, so the
// texture swaps red and blue back and reads the fourth byte as opaque. Drawn one view pixel to a
// display pixel, a pixel is fetched as it is; enlarged or shrunk to half, filtered bilinearly;
// shrunk further, four bilinear taps over each view pixel's footprint average up to 4 × 4 display
// pixels, so that text does not alias. The taps stay within the display's part of the framebuffer.
// The pointer's shape comes with straight alpha and is premultiplied on upload, so that its
// filtered edges keep no dark fringe; it is drawn only over the picture.
internal class PicturePainter {

    val maxTextureSize: Int = IntArray(1).also { GLES30.glGetIntegerv(GLES30.GL_MAX_TEXTURE_SIZE, it, 0) }[0]

    private val program = link(VERTEX_SHADER, FRAGMENT_SHADER)
    private val vertexArray = IntArray(1).also { GLES30.glGenVertexArrays(1, it, 0) }[0]
    private val place = GLES30.glGetUniformLocation(program, "u_place")
    private val texels = GLES30.glGetUniformLocation(program, "u_texels")
    private val bounds = GLES30.glGetUniformLocation(program, "u_bounds")
    private val footprint = GLES30.glGetUniformLocation(program, "u_footprint")
    private val mode = GLES30.glGetUniformLocation(program, "u_mode")

    private var picture = 0
    private var pictureWidth = 0
    private var pictureHeight = 0
    private var generation = 0L
    private var pointer = 0
    private var pointerShape: PointerShape? = null

    init {
        GLES30.glUseProgram(program)
        GLES30.glUniform1i(GLES30.glGetUniformLocation(program, "u_picture"), 0)
    }

    val hasPicture: Boolean get() = picture != 0

    // Another session's pictures start over at generation 1.
    fun forget() {
        deleteTexture(picture)
        picture = 0
        pictureWidth = 0
        pictureHeight = 0
        generation = 0
    }

    // False for a picture larger than a texture may be, which is not drawn.
    fun upload(frame: Frame): Boolean {
        if (frame.width > maxTextureSize || frame.height > maxTextureSize) {
            forget()
            return false
        }
        val whole = picture == 0 || frame.generation != generation ||
            frame.width != pictureWidth || frame.height != pictureHeight
        if (whole) {
            deleteTexture(picture)
            picture = texture(frame.width, frame.height, opaque = true)
            pictureWidth = frame.width
            pictureHeight = frame.height
            generation = frame.generation
        }
        GLES30.glBindTexture(GLES30.GL_TEXTURE_2D, picture)
        GLES30.glPixelStorei(GLES30.GL_UNPACK_ALIGNMENT, BYTES_PER_PIXEL)
        GLES30.glPixelStorei(GLES30.GL_UNPACK_ROW_LENGTH, frame.stride / BYTES_PER_PIXEL)
        if (whole) {
            copy(frame, 0, 0, frame.width, frame.height)
        } else {
            val rects = frame.dirty
            for (at in rects.indices step RECT_FIELDS) {
                copy(frame, rects[at + X], rects[at + Y], rects[at + WIDTH], rects[at + HEIGHT])
            }
        }
        GLES30.glPixelStorei(GLES30.GL_UNPACK_ROW_LENGTH, 0)
        GLES30.glPixelStorei(GLES30.GL_UNPACK_SKIP_PIXELS, 0)
        GLES30.glPixelStorei(GLES30.GL_UNPACK_SKIP_ROWS, 0)
        return true
    }

    // A rectangle bounded by the picture, so that a wrong one cannot read beyond the buffer.
    private fun copy(frame: Frame, x: Int, y: Int, width: Int, height: Int) {
        val left = x.coerceIn(0, frame.width)
        val top = y.coerceIn(0, frame.height)
        val right = (x + width).coerceIn(left, frame.width)
        val bottom = (y + height).coerceIn(top, frame.height)
        if (right == left || bottom == top) return
        GLES30.glPixelStorei(GLES30.GL_UNPACK_SKIP_PIXELS, left)
        GLES30.glPixelStorei(GLES30.GL_UNPACK_SKIP_ROWS, top)
        GLES30.glTexSubImage2D(
            GLES30.GL_TEXTURE_2D, 0, left, top, right - left, bottom - top,
            GLES30.GL_RGBA, GLES30.GL_UNSIGNED_BYTE, frame.pixels,
        )
    }

    fun pointer(shape: PointerShape) {
        if (shape === pointerShape) return
        pointerShape = shape
        deleteTexture(pointer)
        pointer = 0
        if (shape.width <= 0 || shape.height <= 0 || shape.bgra.size < shape.width * shape.height * BYTES_PER_PIXEL) {
            return
        }
        pointer = texture(shape.width, shape.height, opaque = false)
        GLES30.glPixelStorei(GLES30.GL_UNPACK_ALIGNMENT, BYTES_PER_PIXEL)
        GLES30.glTexSubImage2D(
            GLES30.GL_TEXTURE_2D, 0, 0, 0, shape.width, shape.height,
            GLES30.GL_RGBA, GLES30.GL_UNSIGNED_BYTE, ByteBuffer.wrap(premultiplied(shape)),
        )
    }


    // Black around the picture and under whatever the scene's area leaves out. `cursor` is in the
    // display's pixels.
    fun draw(scene: Scene?, cursor: RemoteRect?, width: Int, height: Int) {
        GLES30.glViewport(0, 0, width, height)
        GLES30.glDisable(GLES30.GL_SCISSOR_TEST)
        GLES30.glDisable(GLES30.GL_BLEND)
        GLES30.glClearColor(0f, 0f, 0f, 1f)
        GLES30.glClear(GLES30.GL_COLOR_BUFFER_BIT)
        val viewport = scene?.viewport?.takeUnless { it.isEmpty || picture == 0 || width <= 0 || height <= 0 }
        if (scene == null || viewport == null) return
        // A layout and the picture can disagree for a moment while the Mac changes its size.
        val source = scene.source
        val x = source.x.coerceIn(0, pictureWidth)
        val y = source.y.coerceIn(0, pictureHeight)
        val shownWidth = min(source.x + source.width, pictureWidth) - x
        val shownHeight = min(source.y + source.height, pictureHeight) - y
        if (shownWidth <= 0 || shownHeight <= 0) return
        val area = viewport.area
        GLES30.glEnable(GLES30.GL_SCISSOR_TEST)
        scissor(area.left, area.top, area.right, area.bottom, width, height)
        GLES30.glUseProgram(program)
        GLES30.glBindVertexArray(vertexArray)
        GLES30.glActiveTexture(GLES30.GL_TEXTURE0)
        GLES30.glBindTexture(GLES30.GL_TEXTURE_2D, picture)
        val scale = viewport.scale
        val left = viewport.left + (x - source.x) * scale
        val top = viewport.top + (y - source.y) * scale
        val right = left + shownWidth * scale
        val bottom = top + shownHeight * scale
        quad(left, top, right, bottom, width, height)
        GLES30.glUniform4f(texels, x.toFloat(), y.toFloat(), shownWidth.toFloat(), shownHeight.toFloat())
        GLES30.glUniform4f(
            bounds,
            x + HALF,
            y + HALF,
            x + shownWidth - HALF,
            y + shownHeight - HALF,
        )
        GLES30.glUniform1f(footprint, (1 / scale).toFloat())
        GLES30.glUniform1i(
            mode,
            when {
                scale == 1.0 -> MODE_EXACT
                scale >= BOX_BELOW -> MODE_LINEAR
                else -> MODE_BOX
            },
        )
        GLES30.glDrawArrays(GLES30.GL_TRIANGLE_STRIP, 0, QUAD_VERTICES)
        if (cursor != null && pointer != 0) {
            val shownLeft = max(left, area.left)
            val shownTop = max(top, area.top)
            scissor(shownLeft, shownTop, min(right, area.right), min(bottom, area.bottom), width, height)
            drawPointer(viewport, cursor, width, height)
        }
    }

    private fun drawPointer(viewport: Viewport, cursor: RemoteRect, width: Int, height: Int) {
        val shape = pointerShape ?: return
        val origin = viewport.toView(cursor.left, cursor.top)
        val scale = viewport.scale
        GLES30.glBindTexture(GLES30.GL_TEXTURE_2D, pointer)
        GLES30.glEnable(GLES30.GL_BLEND)
        GLES30.glBlendFunc(GLES30.GL_ONE, GLES30.GL_ONE_MINUS_SRC_ALPHA)
        quad(origin.x, origin.y, origin.x + cursor.width * scale, origin.y + cursor.height * scale, width, height)
        GLES30.glUniform4f(texels, 0f, 0f, shape.width.toFloat(), shape.height.toFloat())
        GLES30.glUniform1i(mode, MODE_POINTER)
        GLES30.glDrawArrays(GLES30.GL_TRIANGLE_STRIP, 0, QUAD_VERTICES)
        GLES30.glDisable(GLES30.GL_BLEND)
    }

    // In view pixels, top left first; the shader takes clip space, whose y grows upwards.
    @Suppress("LongParameterList")
    private fun quad(left: Double, top: Double, right: Double, bottom: Double, width: Int, height: Int) {
        GLES30.glUniform4f(
            place,
            (left / width * 2 - 1).toFloat(),
            (1 - top / height * 2).toFloat(),
            (right / width * 2 - 1).toFloat(),
            (1 - bottom / height * 2).toFloat(),
        )
    }

    fun release() {
        deleteTexture(picture)
        deleteTexture(pointer)
        picture = 0
        pointer = 0
        pointerShape = null
        GLES30.glDeleteVertexArrays(1, intArrayOf(vertexArray), 0)
        GLES30.glDeleteProgram(program)
    }

    private fun deleteTexture(texture: Int) {
        if (texture != 0) GLES30.glDeleteTextures(1, intArrayOf(texture), 0)
    }

    private fun texture(width: Int, height: Int, opaque: Boolean): Int {
        val texture = IntArray(1).also { GLES30.glGenTextures(1, it, 0) }[0]
        GLES30.glBindTexture(GLES30.GL_TEXTURE_2D, texture)
        GLES30.glTexStorage2D(GLES30.GL_TEXTURE_2D, 1, GLES30.GL_RGBA8, width, height)
        GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, GLES30.GL_TEXTURE_MIN_FILTER, GLES30.GL_LINEAR)
        GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, GLES30.GL_TEXTURE_MAG_FILTER, GLES30.GL_LINEAR)
        GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, GLES30.GL_TEXTURE_WRAP_S, GLES30.GL_CLAMP_TO_EDGE)
        GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, GLES30.GL_TEXTURE_WRAP_T, GLES30.GL_CLAMP_TO_EDGE)
        GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, GLES30.GL_TEXTURE_SWIZZLE_R, GLES30.GL_BLUE)
        GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, GLES30.GL_TEXTURE_SWIZZLE_B, GLES30.GL_RED)
        if (opaque) GLES30.glTexParameteri(GLES30.GL_TEXTURE_2D, GLES30.GL_TEXTURE_SWIZZLE_A, GLES30.GL_ONE)
        return texture
    }

    private companion object {
        // x, y, width and height of each rectangle that changed.
        const val RECT_FIELDS = 4
        const val X = 0
        const val Y = 1
        const val WIDTH = 2
        const val HEIGHT = 3
        const val QUAD_VERTICES = 4
        const val HALF = 0.5f
        // Below half a view pixel to a display pixel, bilinear filtering alone skips pixels.
        const val BOX_BELOW = 0.5
        const val MODE_EXACT = 0
        const val MODE_LINEAR = 1
        const val MODE_BOX = 2
        const val MODE_POINTER = 3

        // A strip of four vertices without attributes: gl_VertexID picks the corner.
        const val VERTEX_SHADER = """#version 300 es
            uniform vec4 u_place;
            uniform vec4 u_texels;
            out vec2 v_texel;
            void main() {
                vec2 corner = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
                gl_Position = vec4(mix(u_place.xy, u_place.zw, corner), 0.0, 1.0);
                v_texel = u_texels.xy + corner * u_texels.zw;
            }
        """

        const val FRAGMENT_SHADER = """#version 300 es
            precision highp float;
            uniform sampler2D u_picture;
            uniform int u_mode;
            uniform vec4 u_bounds;
            uniform float u_footprint;
            in vec2 v_texel;
            out vec4 colour;
            vec3 tap(vec2 at) {
                vec2 size = vec2(textureSize(u_picture, 0));
                return texture(u_picture, clamp(at, u_bounds.xy, u_bounds.zw) / size).rgb;
            }
            void main() {
                if (u_mode == 0) {
                    vec2 texel = clamp(floor(v_texel), u_bounds.xy - 0.5, u_bounds.zw - 0.5);
                    colour = vec4(texelFetch(u_picture, ivec2(texel), 0).rgb, 1.0);
                } else if (u_mode == 1) {
                    colour = vec4(tap(v_texel), 1.0);
                } else if (u_mode == 2) {
                    float d = 0.25 * u_footprint;
                    vec3 sum = tap(v_texel + vec2(-d, -d)) + tap(v_texel + vec2(d, -d))
                        + tap(v_texel + vec2(-d, d)) + tap(v_texel + vec2(d, d));
                    colour = vec4(sum * 0.25, 1.0);
                } else {
                    colour = texture(u_picture, v_texel / vec2(textureSize(u_picture, 0)));
                }
            }
        """

        fun link(vertex: String, fragment: String): Int {
            val program = GLES30.glCreateProgram()
            val shaders = listOf(compile(GLES30.GL_VERTEX_SHADER, vertex), compile(GLES30.GL_FRAGMENT_SHADER, fragment))
            shaders.forEach { GLES30.glAttachShader(program, it) }
            GLES30.glLinkProgram(program)
            shaders.forEach(GLES30::glDeleteShader)
            val linked = IntArray(1).also { GLES30.glGetProgramiv(program, GLES30.GL_LINK_STATUS, it, 0) }[0]
            check(linked != 0) { "The picture's shaders did not link: ${GLES30.glGetProgramInfoLog(program)}" }
            return program
        }

        fun compile(type: Int, source: String): Int {
            val shader = GLES30.glCreateShader(type)
            GLES30.glShaderSource(shader, source)
            GLES30.glCompileShader(shader)
            val compiled = IntArray(1).also { GLES30.glGetShaderiv(shader, GLES30.GL_COMPILE_STATUS, it, 0) }[0]
            check(compiled != 0) { "A shader of the picture did not compile: ${GLES30.glGetShaderInfoLog(shader)}" }
            return shader
        }
    }
}

private const val BYTES_PER_PIXEL = 4
private const val ALPHA = 3
private const val BYTE = 0xFF

private fun premultiplied(shape: PointerShape): ByteArray {
    val pixels = shape.bgra.copyOf(shape.width * shape.height * BYTES_PER_PIXEL)
    for (at in pixels.indices step BYTES_PER_PIXEL) {
        val alpha = pixels[at + ALPHA].toInt() and BYTE
        if (alpha == BYTE) continue
        for (channel in 0 until ALPHA) {
            val value = pixels[at + channel].toInt() and BYTE
            pixels[at + channel] = ((value * alpha + BYTE / 2) / BYTE).toByte()
        }
    }
    return pixels
}

// In view pixels, top left first, widened to whole pixels and bounded by the surface.
@Suppress("LongParameterList")
private fun scissor(left: Double, top: Double, right: Double, bottom: Double, width: Int, height: Int) {
    val clipLeft = floor(left).toInt().coerceIn(0, width)
    val clipTop = floor(top).toInt().coerceIn(0, height)
    val clipRight = ceil(right).toInt().coerceIn(clipLeft, width)
    val clipBottom = ceil(bottom).toInt().coerceIn(clipTop, height)
    GLES30.glScissor(clipLeft, height - clipBottom, clipRight - clipLeft, clipBottom - clipTop)
}
