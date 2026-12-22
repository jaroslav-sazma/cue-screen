package app.cue.screen.render

import android.opengl.EGL14
import android.opengl.EGLConfig
import android.opengl.EGLContext
import android.opengl.EGLDisplay
import android.opengl.EGLExt
import android.opengl.EGLSurface
import android.view.Surface

// An OpenGL ES 3 context of its own and the surfaces it draws into, used on one thread. The
// window's buffers are opaque 8-bit RGB without a colour space attribute, so that what the shaders
// write reaches the buffer unconverted and the compositor reads it as sRGB, which is what the Mac
// sends: the macOS client likewise draws the picture's values untouched into an sRGB layer, and
// filters them as they are. A window of EGL_GL_COLORSPACE_SRGB_KHR would encode on write what the
// shaders read unencoded, and lighten the picture's mid-tones.
@Suppress("TooManyFunctions") // the context, its surfaces and the choice of its config
internal class EglCore {

    private val display: EGLDisplay = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY)
    private val config: EGLConfig
    private val context: EGLContext

    // A surface of a pixel, current whenever no window is, for creating and deleting the GL objects.
    private val idle: EGLSurface

    init {
        check(display != EGL14.EGL_NO_DISPLAY) { "No EGL display" }
        val version = IntArray(2)
        check(EGL14.eglInitialize(display, version, 0, version, 1)) { "EGL did not initialize: ${error()}" }
        config = chooseConfig()
        context = EGL14.eglCreateContext(
            display,
            config,
            EGL14.EGL_NO_CONTEXT,
            intArrayOf(EGL14.EGL_CONTEXT_CLIENT_VERSION, GLES_VERSION, EGL14.EGL_NONE),
            0,
        )
        check(context != EGL14.EGL_NO_CONTEXT) { "No OpenGL ES 3 context: ${error()}" }
        idle = pbuffer(1, 1)
        makeCurrent(idle)
    }

    fun window(surface: Surface): EGLSurface? {
        val window = EGL14.eglCreateWindowSurface(display, config, surface, intArrayOf(EGL14.EGL_NONE), 0)
        return window.takeUnless { it == EGL14.EGL_NO_SURFACE }
    }

    fun pbuffer(width: Int, height: Int): EGLSurface {
        val attributes = intArrayOf(EGL14.EGL_WIDTH, width, EGL14.EGL_HEIGHT, height, EGL14.EGL_NONE)
        val surface = EGL14.eglCreatePbufferSurface(display, config, attributes, 0)
        check(surface != EGL14.EGL_NO_SURFACE) { "No pbuffer: ${error()}" }
        return surface
    }

    fun makeCurrent(surface: EGLSurface = idle): Boolean = EGL14.eglMakeCurrent(display, surface, surface, context)

    // False when the context is gone, as after the GPU was reset.
    fun swap(surface: EGLSurface): Boolean = EGL14.eglSwapBuffers(display, surface) || !lost()

    // Whether the call that just failed lost the context.
    fun lost(): Boolean = EGL14.eglGetError() == EGL14.EGL_CONTEXT_LOST

    fun release(surface: EGLSurface) {
        if (EGL14.eglGetCurrentSurface(EGL14.EGL_DRAW) == surface) makeCurrent(idle)
        EGL14.eglDestroySurface(display, surface)
    }

    fun release() {
        EGL14.eglMakeCurrent(display, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT)
        EGL14.eglDestroySurface(display, idle)
        EGL14.eglDestroyContext(display, context)
        EGL14.eglReleaseThread()
    }

    // Exactly 8-bit red, green and blue without alpha, for windows and pbuffers alike: eglChooseConfig
    // would put configs with alpha first.
    private fun chooseConfig(): EGLConfig {
        val wanted = intArrayOf(
            EGL14.EGL_RED_SIZE, CHANNEL_BITS,
            EGL14.EGL_GREEN_SIZE, CHANNEL_BITS,
            EGL14.EGL_BLUE_SIZE, CHANNEL_BITS,
            EGL14.EGL_RENDERABLE_TYPE, EGLExt.EGL_OPENGL_ES3_BIT_KHR,
            EGL14.EGL_SURFACE_TYPE, EGL14.EGL_WINDOW_BIT or EGL14.EGL_PBUFFER_BIT,
            EGL14.EGL_NONE,
        )
        val count = IntArray(1)
        val configs = arrayOfNulls<EGLConfig>(MAX_CONFIGS)
        check(EGL14.eglChooseConfig(display, wanted, 0, configs, 0, configs.size, count, 0)) {
            "No EGL config: ${error()}"
        }
        val candidates = configs.take(count[0]).filterNotNull()
        return candidates.firstOrNull { attribute(it, EGL14.EGL_ALPHA_SIZE) == 0 && exact(it) }
            ?: candidates.firstOrNull(::exact)
            ?: error("No 8-bit EGL config")
    }

    private fun exact(config: EGLConfig): Boolean =
        COLOUR_SIZES.all { attribute(config, it) == CHANNEL_BITS }

    private fun attribute(config: EGLConfig, name: Int): Int {
        val value = IntArray(1)
        return if (EGL14.eglGetConfigAttrib(display, config, name, value, 0)) value[0] else -1
    }

    private fun error(): String = "0x%x".format(EGL14.eglGetError())

    private companion object {
        const val GLES_VERSION = 3
        const val CHANNEL_BITS = 8
        const val MAX_CONFIGS = 64
        val COLOUR_SIZES = listOf(EGL14.EGL_RED_SIZE, EGL14.EGL_GREEN_SIZE, EGL14.EGL_BLUE_SIZE)
    }
}
