package app.cue.screen.screencore

import app.cue.screen.screencore.InputCommand.Key

// The X11 keysyms the Mac reads, as the macOS client sends them.
object Keysym {
    const val BACKSPACE = 0xff08
    const val TAB = 0xff09
    const val RETURN = 0xff0d
    const val ESCAPE = 0xff1b
    const val HOME = 0xff50
    const val LEFT = 0xff51
    const val UP = 0xff52
    const val RIGHT = 0xff53
    const val DOWN = 0xff54
    const val PAGE_UP = 0xff55
    const val PAGE_DOWN = 0xff56
    const val END = 0xff57
    const val KEYPAD_ENTER = 0xff8d
    const val F1 = 0xffbe
    const val SHIFT_L = 0xffe1
    const val CONTROL_L = 0xffe3

    // The Mac takes Meta for Option and Super for Command; Alt would arrive as Command.
    const val META_L = 0xffe7
    const val SUPER_L = 0xffeb
    const val DELETE = 0xffff

    private const val UNICODE = 0x0100_0000
    private val PRINTABLE_ASCII = 0x20..0x7e
    private val PRINTABLE_LATIN_1 = 0xa0..0xff
    private const val LATIN_1_END = 0xff

    // Latin-1 is its own keysym, any other character 0x01000000 plus its code point, one outside
    // the Basic Multilingual Plane, such as an emoji, too. Control characters and lone halves of
    // a surrogate pair have none.
    fun of(codePoint: Int): Int? = when {
        codePoint in PRINTABLE_ASCII || codePoint in PRINTABLE_LATIN_1 -> codePoint
        codePoint <= LATIN_1_END -> null
        codePoint in Char.MIN_SURROGATE.code..Char.MAX_SURROGATE.code -> null
        codePoint <= Character.MAX_CODE_POINT -> UNICODE + codePoint
        else -> null
    }
}

// In the order they go down, as the macOS client presses them.
enum class ModifierKey(val keysym: Int) {
    SHIFT(Keysym.SHIFT_L),
    CONTROL(Keysym.CONTROL_L),
    OPTION(Keysym.META_L),
    COMMAND(Keysym.SUPER_L),
}

// A modifier of the special keys' bar: off, for the next key or character only, or locked on.
enum class Latch { OFF, ONCE, LOCKED }

// What typing sends the Mac. A key or a character goes as a press and a release. A modifier tapped
// once on the bar goes down just before the next one and up right after it, and is off then; one
// locked on the bar, and one a hardware keyboard holds, stays down on the Mac until it is let go,
// so that a locked Command and Tab after Tab go through the app switcher. The Mac reads Shift from
// a letter's case, so Shift makes the letter uppercase, and Command or Control without Shift makes
// it lowercase, or a shortcut typed with the phone's keyboard shifted would arrive with Shift.
@Suppress("TooManyFunctions") // one per kind of key
class KeyboardInput {

    private val latches = ModifierKey.entries.associateWith { Latch.OFF }.toMutableMap()
    private var hardware: Set<ModifierKey> = emptySet()
    private var held: Set<ModifierKey> = emptySet()

    val latched: Map<ModifierKey, Latch> get() = latches.toMap()

    // Whether the next key or character goes with a modifier.
    val isModified: Boolean get() = held.isNotEmpty() || latches.values.any { it != Latch.OFF }

    // Whether the Mac holds `modifier` down for the keyboard.
    fun holds(modifier: ModifierKey): Boolean = modifier in held

    // Another source's chord, such as a swipe's Control and arrow, without the presses and
    // releases of the modifiers the keyboard holds, or the chord's release would let go of a
    // modifier still held here.
    fun alongside(commands: List<InputCommand>): List<InputCommand> {
        val ours = held.map { it.keysym }.toSet()
        return commands.filterNot { it is Key && it.keysym in ours }
    }

    // Off goes on for one key, anything else off.
    fun tap(modifier: ModifierKey): List<Key> {
        latches[modifier] = if (latches.getValue(modifier) == Latch.OFF) Latch.ONCE else Latch.OFF
        return sync()
    }

    fun lock(modifier: ModifierKey): List<Key> {
        latches[modifier] = Latch.LOCKED
        return sync()
    }

    // The modifiers a hardware keyboard holds down, as each of its key events reports them.
    fun hold(modifiers: Set<ModifierKey>): List<Key> {
        hardware = modifiers
        return sync()
    }

    // A Return for a line break, of whatever kind, a Tab for a tab, and nothing for any other
    // control character. Only the first character goes with the modifiers tapped once.
    fun text(text: CharSequence): List<Key> {
        val out = mutableListOf<Key>()
        var lastCodePoint = 0
        text.codePoints().forEach { codePoint ->
            if (!(codePoint == LINE_FEED && lastCodePoint == CARRIAGE_RETURN)) out += character(codePoint)
            lastCodePoint = codePoint
        }
        return out
    }

    fun character(codePoint: Int): List<Key> {
        val keysym = when (codePoint) {
            LINE_FEED, CARRIAGE_RETURN, LINE_SEPARATOR, PARAGRAPH_SEPARATOR -> Keysym.RETURN
            TAB -> Keysym.TAB
            else -> Keysym.of(cased(codePoint))
        }
        return keysym?.let(::key).orEmpty()
    }

    fun key(keysym: Int): List<Key> {
        val once = ModifierKey.entries.filter { latches[it] == Latch.ONCE && it !in held }
        for (modifier in ModifierKey.entries) {
            if (latches[modifier] == Latch.ONCE) latches[modifier] = Latch.OFF
        }
        return once.map { Key(it.keysym, true) } + listOf(Key(keysym, true), Key(keysym, false)) +
            once.reversed().map { Key(it.keysym, false) }
    }

    // As many presses as the keyboard deletes characters, up to a limit, so that a keyboard that
    // asks for an absurd count does not flood the Mac.
    fun backspaces(count: Int): List<Key> = repeated(Keysym.BACKSPACE, count)

    fun forwardDeletes(count: Int): List<Key> = repeated(Keysym.DELETE, count)

    // Every modifier off and up on the Mac, as when the keyboard goes away.
    fun releaseAll(): List<Key> {
        latches.replaceAll { _, _ -> Latch.OFF }
        hardware = emptySet()
        return sync()
    }

    // Every modifier off, with nothing sent: for another connection, which holds nothing yet.
    fun reset() {
        latches.replaceAll { _, _ -> Latch.OFF }
        hardware = emptySet()
        held = emptySet()
    }

    private fun repeated(keysym: Int, count: Int): List<Key> =
        (0 until count.coerceIn(0, MAX_REPEAT)).flatMap { key(keysym) }

    private fun cased(codePoint: Int): Int {
        val active = held + latches.filterValues { it != Latch.OFF }.keys
        return when {
            ModifierKey.SHIFT in active -> Character.toUpperCase(codePoint)
            ModifierKey.COMMAND in active || ModifierKey.CONTROL in active -> Character.toLowerCase(codePoint)
            else -> codePoint
        }
    }

    private fun sync(): List<Key> {
        val wanted = latches.filterValues { it == Latch.LOCKED }.keys + hardware
        val releases = ModifierKey.entries.reversed().filter { it in held && it !in wanted }
        val presses = ModifierKey.entries.filter { it in wanted && it !in held }
        held = wanted
        return releases.map { Key(it.keysym, false) } + presses.map { Key(it.keysym, true) }
    }

    companion object {
        const val MAX_REPEAT = 256
        private const val TAB = 0x09
        private const val LINE_FEED = 0x0a
        private const val CARRIAGE_RETURN = 0x0d
        private const val LINE_SEPARATOR = 0x2028
        private const val PARAGRAPH_SEPARATOR = 0x2029
    }
}

// The key codes and meta state bits of android.view.KeyEvent a hardware keyboard sends, which
// the app's tests hold to the SDK's: the keys whose keysym does not depend on the layout, and the
// modifiers. Insert has no key on a Mac, and Caps Lock, Fn and Sym go nowhere: the layout has
// applied them to the character already.
object HardwareKeys {
    const val DPAD_UP = 19
    const val DPAD_DOWN = 20
    const val DPAD_LEFT = 21
    const val DPAD_RIGHT = 22
    const val ALT_LEFT = 57
    const val ALT_RIGHT = 58
    const val SHIFT_LEFT = 59
    const val SHIFT_RIGHT = 60
    const val TAB = 61
    const val SYM = 63
    const val ENTER = 66
    const val DEL = 67
    const val PAGE_UP = 92
    const val PAGE_DOWN = 93
    const val ESCAPE = 111
    const val FORWARD_DEL = 112
    const val CTRL_LEFT = 113
    const val CTRL_RIGHT = 114
    const val CAPS_LOCK = 115
    const val META_LEFT = 117
    const val META_RIGHT = 118
    const val FUNCTION = 119
    const val MOVE_HOME = 122
    const val MOVE_END = 123
    const val F1 = 131
    const val F12 = 142
    const val NUMPAD_ENTER = 160

    const val META_SHIFT_ON = 0x1
    const val META_ALT_ON = 0x2
    const val META_CTRL_ON = 0x1000
    const val META_META_ON = 0x10000

    private val named = mapOf(
        DPAD_UP to Keysym.UP,
        DPAD_DOWN to Keysym.DOWN,
        DPAD_LEFT to Keysym.LEFT,
        DPAD_RIGHT to Keysym.RIGHT,
        TAB to Keysym.TAB,
        ENTER to Keysym.RETURN,
        DEL to Keysym.BACKSPACE,
        PAGE_UP to Keysym.PAGE_UP,
        PAGE_DOWN to Keysym.PAGE_DOWN,
        ESCAPE to Keysym.ESCAPE,
        FORWARD_DEL to Keysym.DELETE,
        MOVE_HOME to Keysym.HOME,
        MOVE_END to Keysym.END,
        NUMPAD_ENTER to Keysym.KEYPAD_ENTER,
    ) + (F1..F12).associateWith { Keysym.F1 + it - F1 }

    private val modifierKeys = setOf(
        ALT_LEFT, ALT_RIGHT, SHIFT_LEFT, SHIFT_RIGHT, CTRL_LEFT, CTRL_RIGHT, META_LEFT, META_RIGHT, CAPS_LOCK,
        FUNCTION, SYM,
    )

    private val modifierOf = mapOf(
        SHIFT_LEFT to ModifierKey.SHIFT,
        SHIFT_RIGHT to ModifierKey.SHIFT,
        CTRL_LEFT to ModifierKey.CONTROL,
        CTRL_RIGHT to ModifierKey.CONTROL,
        ALT_LEFT to ModifierKey.OPTION,
        ALT_RIGHT to ModifierKey.OPTION,
        META_LEFT to ModifierKey.COMMAND,
        META_RIGHT to ModifierKey.COMMAND,
    )

    fun keysym(keyCode: Int): Int? = named[keyCode]

    fun isModifier(keyCode: Int): Boolean = keyCode in modifierKeys

    // The modifiers held after a key event with `metaState`, normalized. A modifier's own key-up
    // may still report it, so its release always lets go of it; a cancelled event lets go of all
    // of them.
    fun held(keyCode: Int, metaState: Int, released: Boolean, canceled: Boolean): Set<ModifierKey> = when {
        canceled -> emptySet()
        released -> modifiers(metaState) - setOfNotNull(modifierOf[keyCode])
        else -> modifiers(metaState)
    }

    // The Meta key, Windows' or Chrome OS's search key, is Command.
    fun modifiers(metaState: Int): Set<ModifierKey> = buildSet {
        if (metaState and META_SHIFT_ON != 0) add(ModifierKey.SHIFT)
        if (metaState and META_CTRL_ON != 0) add(ModifierKey.CONTROL)
        if (metaState and META_ALT_ON != 0) add(ModifierKey.OPTION)
        if (metaState and META_META_ON != 0) add(ModifierKey.COMMAND)
    }

    // A shortcut's character is what the key types with Shift alone, without Caps Lock, as on the
    // macOS client, so that Command-Z under Caps Lock does not arrive as Command-Shift-Z.
    fun isShortcut(metaState: Int): Boolean = metaState and (META_CTRL_ON or META_META_ON) != 0
}
