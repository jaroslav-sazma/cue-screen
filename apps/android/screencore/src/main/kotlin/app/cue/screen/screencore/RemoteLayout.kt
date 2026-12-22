package app.cue.screen.screencore

data class PixelRect(val x: Int, val y: Int, val width: Int, val height: Int) {
    val isEmpty: Boolean get() = width <= 0 || height <= 0
}

// A display of the Mac. Its id is the Mac's uint32_t, kept as an Int bit for bit.
data class RemoteDisplay(
    val id: Int,
    val flags: Int,
    val density: Double,
    val points: PixelRect,
    val pixels: PixelRect,
    // The part of the framebuffer it fills; empty while the Mac does not send it.
    val framebuffer: PixelRect,
) {
    val isMain: Boolean get() = flags and MAIN_FLAG != 0

    private companion object {
        const val MAIN_FLAG = 0x01
    }
}

data class RemoteLayout(
    val displays: List<RemoteDisplay>,
    val framebufferWidth: Int,
    val framebufferHeight: Int,
    // The display the Mac sends, or null for all of them in one framebuffer.
    val current: Int?,
    val flags: Int,
) {
    val isLoginWindow: Boolean get() = flags and LOGIN_WINDOW_FLAG != 0

    companion object {
        // id, flags, then the points, the pixels and the part of the framebuffer, each x, y,
        // width, height: core/crates/ffi/src/pack.rs.
        const val DISPLAY_FIELDS = 14
        private const val LOGIN_WINDOW_FLAG = 0x10
        private const val RECT_FIELDS = 4
        private const val POINTS = 2
        private const val PIXELS = 6
        private const val FRAMEBUFFER = 10

        @Suppress("LongParameterList")
        fun unpack(
            fields: IntArray,
            densities: DoubleArray,
            framebufferWidth: Int,
            framebufferHeight: Int,
            current: Int,
            flags: Int,
        ): RemoteLayout {
            require(fields.size == densities.size * DISPLAY_FIELDS) { "a display has $DISPLAY_FIELDS fields" }
            val displays = densities.indices.map { index ->
                val at = index * DISPLAY_FIELDS
                fun rect(offset: Int): PixelRect {
                    val field = fields.slice(at + offset until at + offset + RECT_FIELDS)
                    return PixelRect(x = field[0], y = field[1], width = field[2], height = field.last())
                }
                RemoteDisplay(
                    id = fields[at],
                    flags = fields[at + 1],
                    density = densities[index],
                    points = rect(POINTS),
                    pixels = rect(PIXELS),
                    framebuffer = rect(FRAMEBUFFER),
                )
            }
            return RemoteLayout(
                displays = displays,
                framebufferWidth = framebufferWidth,
                framebufferHeight = framebufferHeight,
                current = current.takeIf { it != CueAbi.ALL_DISPLAYS },
                flags = flags,
            )
        }
    }
}
