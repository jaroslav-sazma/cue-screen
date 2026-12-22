package app.cue.screen.ui

import android.view.KeyCharacterMap
import android.view.KeyEvent
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.cue.screen.screencore.HardwareKeys
import app.cue.screen.screencore.InputCommand
import app.cue.screen.screencore.KeyboardInput
import app.cue.screen.screencore.Latch
import app.cue.screen.screencore.ModifierKey

// The session's typing, on the main thread: what the keyboard's view, the special keys' bar and a
// hardware keyboard type goes through KeyboardInput to `send`, in the order it came. Text the
// keyboard is still composing stays on the phone, in `composing`, until it is committed; a click on
// the picture or a key of the bar commits it first, so that it lands where the Mac's cursor was.
@Stable
@Suppress("TooManyFunctions") // one per kind of key
internal class SessionKeyboard(private val send: (List<InputCommand>) -> Unit) {

    private val input = KeyboardInput()

    var latches: Map<ModifierKey, Latch> by mutableStateOf(input.latched)
        private set

    var composing: String by mutableStateOf("")
        private set

    var view: RemoteKeyboardView? = null

    // The accent of a hardware keyboard's dead key, which waits for the next key.
    private var accent = 0

    val isModified: Boolean get() = input.isModified

    fun show() {
        view?.showKeyboard()
    }

    fun tap(modifier: ModifierKey) {
        flush()
        apply(input.tap(modifier))
    }

    fun lock(modifier: ModifierKey) {
        flush()
        apply(input.lock(modifier))
    }

    fun key(keysym: Int) {
        flush()
        apply(input.key(keysym))
    }

    fun type(text: CharSequence) = apply(input.text(text))

    fun backspaces(count: Int) = apply(input.backspaces(count))

    fun forwardDeletes(count: Int) = apply(input.forwardDeletes(count))

    fun showComposing(text: String) {
        composing = text
    }

    // Sends what the keyboard is composing, before something else that goes to the Mac.
    fun flush() {
        view?.commitComposing()
    }

    // When the keyboard goes away, or the screen does: what it composes goes to the Mac first.
    fun putAway() {
        flush()
        release()
    }

    // When the keyboard goes away or the session stops receiving keys: nothing stays down on the
    // Mac, nothing stays switched on.
    fun release() {
        accent = 0
        apply(input.releaseAll())
    }

    // For another connection, which holds nothing yet.
    fun reset() {
        accent = 0
        input.reset()
        latches = input.latched
        composing = ""
    }

    // Keys the keyboard's view receives, from a hardware keyboard or as key events of the
    // keyboard on the screen. A key that is neither a named key nor types anything, such as Back
    // or the volume, is left to the system.
    fun keyDown(event: KeyEvent): Boolean {
        val metaState = KeyEvent.normalizeMetaState(event.metaState)
        val modifiers = HardwareKeys.held(event.keyCode, metaState, released = false, canceled = event.isCanceled)
        val named = HardwareKeys.keysym(event.keyCode)
        val shortcut = HardwareKeys.isShortcut(metaState)
        val meta = if (shortcut) event.metaState and KeyEvent.META_SHIFT_MASK else event.metaState
        val unicode = if (named == null) event.getUnicodeChar(meta) else 0
        val handled = HardwareKeys.isModifier(event.keyCode) || named != null || unicode != 0
        if (HardwareKeys.isModifier(event.keyCode)) {
            apply(input.hold(modifiers))
        } else if (handled) {
            flush()
            val commands = mutableListOf<InputCommand>()
            commands += input.hold(modifiers)
            when {
                named != null -> {
                    accent = 0
                    commands += input.key(named)
                }
                unicode and KeyCharacterMap.COMBINING_ACCENT != 0 && !shortcut ->
                    accent = unicode and KeyCharacterMap.COMBINING_ACCENT_MASK
                else -> commands += character(unicode and KeyCharacterMap.COMBINING_ACCENT_MASK)
            }
            apply(commands)
        }
        return handled
    }

    fun keyUp(event: KeyEvent): Boolean {
        val metaState = KeyEvent.normalizeMetaState(event.metaState)
        if (HardwareKeys.isModifier(event.keyCode) || event.isCanceled) {
            apply(input.hold(HardwareKeys.held(event.keyCode, metaState, released = true, canceled = event.isCanceled)))
        }
        return HardwareKeys.isModifier(event.keyCode) || HardwareKeys.keysym(event.keyCode) != null ||
            event.getUnicodeChar(event.metaState) != 0
    }

    // Input of the picture, whose chords leave alone the modifiers the keyboard holds.
    fun alongside(commands: List<InputCommand>): List<InputCommand> = input.alongside(commands)

    // A dead key composes with the next key where it can; otherwise both are typed.
    private fun character(codePoint: Int): List<InputCommand> {
        val dead = accent
        accent = 0
        if (dead == 0) return input.character(codePoint)
        val composed = KeyEvent.getDeadChar(dead, codePoint)
        return if (composed != 0) input.character(composed) else input.character(dead) + input.character(codePoint)
    }

    private fun apply(commands: List<InputCommand>) {
        latches = input.latched
        if (commands.isNotEmpty()) send(commands)
    }
}
