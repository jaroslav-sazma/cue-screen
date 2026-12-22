package app.cue.screen.screencore

// A rectangle in a display's pixels, fractional where the density is.
data class RemoteRect(val left: Double, val top: Double, val width: Double, val height: Double)

// The Mac's pointer as the session draws it over the picture. Its shapes are in points at any
// density, a pixel to a point, so on a display of two pixels to a point a shape covers twice its
// size in pixels; the position is the hotspot's, in the framebuffer's pixels.
object RemoteCursor {
    @Suppress("LongParameterList")
    fun placement(
        x: Int,
        y: Int,
        source: PixelRect,
        width: Int,
        height: Int,
        hotspotX: Int,
        hotspotY: Int,
        density: Double,
    ): RemoteRect? {
        if (width <= 0 || height <= 0) return null
        val scale = if (density.isFinite() && density > 0) density else 1.0
        return RemoteRect(
            left = x - source.x - hotspotX * scale,
            top = y - source.y - hotspotY * scale,
            width = width * scale,
            height = height * scale,
        )
    }
}
