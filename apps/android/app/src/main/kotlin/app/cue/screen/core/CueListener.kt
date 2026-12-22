package app.cue.screen.core

// What a session reports, called from one thread of the core, one call at a time and never from
// inside a call into it. A method must return quickly, must not throw, and must not wait for a
// thread that may close the client; the arrays it receives are its own.
@Suppress("TooManyFunctions")
interface CueListener {

    fun onState(state: Int)

    // A CueKeyVerdict; DEFER has the login wait for CueClient.trustKey, for five minutes at most.
    fun onServerKey(key: ByteArray): Int

    fun onSession(name: String, key: ByteArray, width: Int, height: Int)

    // The displays as RemoteLayout.unpack reads them; `current` is CueAbi.ALL_DISPLAYS for all.
    @Suppress("LongParameterList")
    fun onLayout(
        displays: IntArray,
        densities: DoubleArray,
        framebufferWidth: Int,
        framebufferHeight: Int,
        current: Int,
        flags: Int,
    )

    // Once until the next CueClient.withFrame.
    fun onFrameReady()

    @Suppress("LongParameterList")
    fun onCursor(id: Int, bgra: ByteArray, width: Int, height: Int, hotspotX: Int, hotspotY: Int)

    fun onCursorPosition(x: Int, y: Int)

    fun onStatus(code: Int)

    fun onKeyboard(source: String, secureInput: Boolean)

    fun onQuality(quality: Int)

    fun onBell()

    // The last call; the message is English, for a log.
    fun onEnded(code: Int, message: String)
}
