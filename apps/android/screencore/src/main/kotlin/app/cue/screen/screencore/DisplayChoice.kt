package app.cue.screen.screencore

// What a connection asks the Mac to send: a CueDisplaySelection and the display it names.
data class DisplayRequest(val selection: Int, val displayId: Int = 0)

// Which of the Mac's displays the session shows, and which part of the framebuffer that is.
object DisplayChoice {

    // The display the framebuffer holds: the one the Mac sends, or its only one; with all of them
    // in one framebuffer, the main one.
    fun shown(layout: RemoteLayout): RemoteDisplay? {
        val sent = layout.displays.filterNot { it.framebuffer.isEmpty }
        return layout.current?.let { id -> layout.displays.firstOrNull { it.id == id } }
            ?: layout.displays.singleOrNull()
            ?: sent.firstOrNull { it.isMain }
            ?: sent.firstOrNull()
    }

    // The part of the framebuffer to draw: all of it until a layout tells which part is the
    // display's. The renderer bounds it by the picture it has, which may be of the size before.
    fun source(layout: RemoteLayout?, framebufferWidth: Int, framebufferHeight: Int): PixelRect {
        val whole = PixelRect(0, 0, framebufferWidth, framebufferHeight)
        val part = layout?.let(::shown)?.framebuffer ?: return whole
        return if (part.isEmpty) whole else part
    }

    // A single display leaves nothing to choose.
    fun options(layout: RemoteLayout?): List<RemoteDisplay> = layout?.displays?.takeIf { it.size > 1 }.orEmpty()

    // The main display unless the user chose another.
    fun request(chosen: Int?): DisplayRequest =
        chosen?.let { DisplayRequest(CueDisplaySelection.ONE, it) } ?: DisplayRequest(CueDisplaySelection.MAIN)

    // The main display is remembered as no choice, so that a new main display is followed.
    fun remembered(display: RemoteDisplay): Int? = display.id.takeUnless { display.isMain }

    // A display chosen on an earlier connection that the Mac no longer has.
    fun isGone(layout: RemoteLayout, chosen: Int?): Boolean = chosen != null && layout.displays.none { it.id == chosen }
}
