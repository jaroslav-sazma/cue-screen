package app.cue.screen.screencore

import app.cue.screen.screencore.InputCommand.Key
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class KeyboardTest {

    private fun tap(keysym: Int) = listOf(Key(keysym, true), Key(keysym, false))

    private fun down(keysym: Int) = Key(keysym, true)

    private fun up(keysym: Int) = Key(keysym, false)

    @Test
    fun `Latin-1 is its own keysym, everything else a Unicode keysym`() {
        assertEquals('a'.code, Keysym.of('a'.code))
        assertEquals(0xe9, Keysym.of('é'.code))
        assertEquals(0xa0, Keysym.of(0xa0), "a no-break space")
        assertEquals(0x0100_010d, Keysym.of('č'.code))
        assertEquals(0x0100_016f, Keysym.of('ů'.code))
        assertEquals(0x0100_20ac, Keysym.of('€'.code))
        assertEquals(0x0101_f600, Keysym.of(0x1f600), "an emoji beyond the Basic Multilingual Plane")
        assertNull(Keysym.of(0x07), "a control character")
        assertNull(Keysym.of(0x7f))
        assertNull(Keysym.of(0x85), "a C1 control character")
        assertNull(Keysym.of(0xd83d), "half of a surrogate pair")
        assertNull(Keysym.of(-1))
        assertNull(Keysym.of(0x110000))
    }

    @Test
    fun `text goes character by character, Czech and emoji included`() {
        val keyboard = KeyboardInput()
        val expected = tap('A'.code) + tap(0x0100_010d) + tap(0x0100_0159) + tap(' '.code) + tap(0x0101_f44d)
        assertEquals(expected, keyboard.text("Ačř 👍"))
    }

    @Test
    fun `a line break is a Return and a tab a Tab, any other control character nothing`() {
        val keyboard = KeyboardInput()
        assertEquals(tap(Keysym.RETURN), keyboard.text("\n"))
        assertEquals(tap(Keysym.RETURN), keyboard.text("\r\n"), "one Return for a Windows line break")
        assertEquals(tap(Keysym.RETURN) + tap(Keysym.RETURN), keyboard.text("\n\n"))
        assertEquals(tap(Keysym.TAB), keyboard.text("\t"))
        assertEquals(tap('a'.code), keyboard.text("\u0007a"))
        assertEquals(emptyList<Key>(), keyboard.text("\uD83D"), "a lone surrogate")
    }

    @Test
    fun `a modifier tapped once goes with the next character only`() {
        val keyboard = KeyboardInput()
        assertEquals(emptyList<Key>(), keyboard.tap(ModifierKey.COMMAND), "nothing goes down yet")
        assertEquals(Latch.ONCE, keyboard.latched[ModifierKey.COMMAND])
        assertTrue(keyboard.isModified)
        val chord = listOf(down(Keysym.SUPER_L)) + tap('c'.code) + up(Keysym.SUPER_L)
        assertEquals(chord + tap('d'.code), keyboard.text("cd"))
        assertEquals(Latch.OFF, keyboard.latched[ModifierKey.COMMAND])
        assertFalse(keyboard.isModified)
        assertEquals(tap('e'.code), keyboard.text("e"))
    }

    @Test
    fun `a second tap takes the modifier off again`() {
        val keyboard = KeyboardInput()
        keyboard.tap(ModifierKey.OPTION)
        assertEquals(emptyList<Key>(), keyboard.tap(ModifierKey.OPTION))
        assertEquals(Latch.OFF, keyboard.latched[ModifierKey.OPTION])
        assertEquals(tap(Keysym.LEFT), keyboard.key(Keysym.LEFT))
    }

    @Test
    fun `modifiers tapped once go down in order and up the other way round`() {
        val keyboard = KeyboardInput()
        keyboard.tap(ModifierKey.COMMAND)
        keyboard.tap(ModifierKey.SHIFT)
        keyboard.tap(ModifierKey.OPTION)
        keyboard.tap(ModifierKey.CONTROL)
        val order = listOf(Keysym.SHIFT_L, Keysym.CONTROL_L, Keysym.META_L, Keysym.SUPER_L)
        val expected = order.map(::down) + tap(Keysym.TAB) + order.reversed().map(::up)
        assertEquals(expected, keyboard.key(Keysym.TAB))
    }

    @Test
    fun `Command or Control makes a letter lowercase, Shift uppercase`() {
        val keyboard = KeyboardInput()
        keyboard.tap(ModifierKey.COMMAND)
        assertEquals(listOf(down(Keysym.SUPER_L)) + tap('c'.code) + up(Keysym.SUPER_L), keyboard.text("C"))
        keyboard.tap(ModifierKey.CONTROL)
        assertEquals(listOf(down(Keysym.CONTROL_L)) + tap(0x0100_010d) + up(Keysym.CONTROL_L), keyboard.text("Č"))
        keyboard.tap(ModifierKey.COMMAND)
        keyboard.tap(ModifierKey.SHIFT)
        val shifted = listOf(down(Keysym.SHIFT_L), down(Keysym.SUPER_L)) + tap('Z'.code) +
            listOf(up(Keysym.SUPER_L), up(Keysym.SHIFT_L))
        assertEquals(shifted, keyboard.text("z"))
        keyboard.tap(ModifierKey.SHIFT)
        assertEquals(listOf(down(Keysym.SHIFT_L)) + tap(0x0100_010c) + up(Keysym.SHIFT_L), keyboard.text("č"))
        keyboard.tap(ModifierKey.OPTION)
        assertEquals(listOf(down(Keysym.META_L)) + tap('E'.code) + up(Keysym.META_L), keyboard.text("E"))
    }

    @Test
    fun `a locked modifier stays down on the Mac until it is tapped again`() {
        val keyboard = KeyboardInput()
        assertEquals(listOf(down(Keysym.SUPER_L)), keyboard.lock(ModifierKey.COMMAND))
        assertEquals(Latch.LOCKED, keyboard.latched[ModifierKey.COMMAND])
        assertEquals(tap(Keysym.TAB) + tap(Keysym.TAB), keyboard.key(Keysym.TAB) + keyboard.key(Keysym.TAB))
        assertEquals(tap('q'.code), keyboard.text("Q"), "held, so still lowercase")
        assertEquals(emptyList<Key>(), keyboard.lock(ModifierKey.COMMAND), "locking again changes nothing")
        assertEquals(listOf(up(Keysym.SUPER_L)), keyboard.tap(ModifierKey.COMMAND))
        assertEquals(Latch.OFF, keyboard.latched[ModifierKey.COMMAND])
    }

    @Test
    fun `a modifier tapped once is locked by a long press and goes down then`() {
        val keyboard = KeyboardInput()
        keyboard.tap(ModifierKey.SHIFT)
        assertEquals(listOf(down(Keysym.SHIFT_L)), keyboard.lock(ModifierKey.SHIFT))
        keyboard.tap(ModifierKey.CONTROL)
        val chord = listOf(down(Keysym.CONTROL_L)) + tap(Keysym.RIGHT) + up(Keysym.CONTROL_L)
        assertEquals(chord, keyboard.key(Keysym.RIGHT), "the locked Shift is down already")
        assertEquals(Latch.LOCKED, keyboard.latched[ModifierKey.SHIFT])
    }

    @Test
    fun `deletes are presses of BackSpace or Delete, the first with the modifiers`() {
        val keyboard = KeyboardInput()
        assertEquals(tap(Keysym.BACKSPACE) + tap(Keysym.BACKSPACE), keyboard.backspaces(2))
        assertEquals(tap(Keysym.DELETE), keyboard.forwardDeletes(1))
        assertEquals(emptyList<Key>(), keyboard.backspaces(0))
        assertEquals(emptyList<Key>(), keyboard.backspaces(-3))
        assertEquals(KeyboardInput.MAX_REPEAT * 2, keyboard.backspaces(Int.MAX_VALUE).size, "bounded")
        keyboard.tap(ModifierKey.OPTION)
        val word = listOf(down(Keysym.META_L)) + tap(Keysym.BACKSPACE) + up(Keysym.META_L) + tap(Keysym.BACKSPACE)
        assertEquals(word, keyboard.backspaces(2))
    }

    @Test
    fun `a control character does not use up a modifier tapped once`() {
        val keyboard = KeyboardInput()
        keyboard.tap(ModifierKey.COMMAND)
        assertEquals(emptyList<Key>(), keyboard.text("\u0000"))
        assertEquals(Latch.ONCE, keyboard.latched[ModifierKey.COMMAND])
    }

    @Test
    fun `a hardware keyboard's modifiers stay down while it holds them`() {
        val keyboard = KeyboardInput()
        assertEquals(listOf(down(Keysym.SUPER_L)), keyboard.hold(setOf(ModifierKey.COMMAND)))
        assertEquals(tap(Keysym.TAB), keyboard.key(Keysym.TAB))
        assertEquals(tap('z'.code), keyboard.character('z'.code))
        assertEquals(
            listOf(down(Keysym.SHIFT_L)),
            keyboard.hold(setOf(ModifierKey.COMMAND, ModifierKey.SHIFT)),
        )
        assertEquals(tap('Z'.code), keyboard.character('z'.code))
        assertEquals(listOf(up(Keysym.SUPER_L), up(Keysym.SHIFT_L)), keyboard.hold(emptySet()))
    }

    @Test
    fun `a modifier both locked and held by the hardware goes up only when neither holds it`() {
        val keyboard = KeyboardInput()
        keyboard.lock(ModifierKey.CONTROL)
        assertEquals(emptyList<Key>(), keyboard.hold(setOf(ModifierKey.CONTROL)))
        assertEquals(emptyList<Key>(), keyboard.tap(ModifierKey.CONTROL))
        assertEquals(listOf(up(Keysym.CONTROL_L)), keyboard.hold(emptySet()))
    }

    @Test
    fun `a modifier's key-up lets go of it even when its meta state still has it`() {
        val shift = HardwareKeys.META_SHIFT_ON
        val control = HardwareKeys.META_CTRL_ON
        assertEquals(
            setOf(ModifierKey.SHIFT),
            HardwareKeys.held(HardwareKeys.SHIFT_LEFT, shift, released = false, canceled = false),
        )
        assertEquals(
            emptySet<ModifierKey>(),
            HardwareKeys.held(HardwareKeys.SHIFT_LEFT, shift, released = true, canceled = false),
        )
        assertEquals(
            setOf(ModifierKey.CONTROL),
            HardwareKeys.held(HardwareKeys.SHIFT_RIGHT, shift or control, released = true, canceled = false),
            "the other modifiers stay",
        )
        assertEquals(
            setOf(ModifierKey.SHIFT, ModifierKey.CONTROL),
            HardwareKeys.held(HardwareKeys.TAB, shift or control, released = true, canceled = false),
            "a key that is no modifier lets go of none",
        )
        assertEquals(
            emptySet<ModifierKey>(),
            HardwareKeys.held(HardwareKeys.TAB, shift or control, released = true, canceled = true),
            "a cancelled event lets go of all",
        )
        val keyboard = KeyboardInput()
        keyboard.hold(HardwareKeys.held(HardwareKeys.META_LEFT, HardwareKeys.META_META_ON, false, false))
        assertEquals(
            listOf(up(Keysym.SUPER_L)),
            keyboard.hold(HardwareKeys.held(HardwareKeys.META_LEFT, HardwareKeys.META_META_ON, true, false)),
        )
    }

    @Test
    fun `a chord leaves alone a modifier the keyboard holds`() {
        val chord = listOf(down(Keysym.CONTROL_L)) + tap(Keysym.UP) + listOf(up(Keysym.CONTROL_L))
        val keyboard = KeyboardInput()
        assertEquals(chord, keyboard.alongside(chord))
        keyboard.tap(ModifierKey.CONTROL)
        assertFalse(keyboard.holds(ModifierKey.CONTROL), "tapped once, it goes down only with the next key")
        assertEquals(chord, keyboard.alongside(chord))
        keyboard.lock(ModifierKey.CONTROL)
        assertTrue(keyboard.holds(ModifierKey.CONTROL))
        assertEquals(tap(Keysym.UP), keyboard.alongside(chord))
        keyboard.tap(ModifierKey.CONTROL)
        keyboard.hold(setOf(ModifierKey.CONTROL))
        assertEquals(tap(Keysym.UP), keyboard.alongside(chord), "held by a hardware keyboard too")
        assertEquals(listOf(up(Keysym.CONTROL_L)), keyboard.hold(emptySet()))
    }

    @Test
    fun `releasing lets go of everything the Mac holds and turns every modifier off`() {
        val keyboard = KeyboardInput()
        keyboard.lock(ModifierKey.SHIFT)
        keyboard.lock(ModifierKey.COMMAND)
        keyboard.tap(ModifierKey.OPTION)
        assertEquals(listOf(up(Keysym.SUPER_L), up(Keysym.SHIFT_L)), keyboard.releaseAll())
        assertTrue(keyboard.latched.values.all { it == Latch.OFF })
        assertFalse(keyboard.isModified)
        assertEquals(emptyList<Key>(), keyboard.releaseAll())
    }

    @Test
    fun `a reset forgets what the Mac held without sending anything`() {
        val keyboard = KeyboardInput()
        keyboard.lock(ModifierKey.COMMAND)
        keyboard.reset()
        assertFalse(keyboard.isModified)
        assertEquals(listOf(down(Keysym.SUPER_L)), keyboard.lock(ModifierKey.COMMAND), "pressed afresh")
    }

    @Test
    fun `a hardware keyboard's named keys and modifiers`() {
        assertEquals(Keysym.BACKSPACE, HardwareKeys.keysym(HardwareKeys.DEL))
        assertEquals(Keysym.DELETE, HardwareKeys.keysym(HardwareKeys.FORWARD_DEL))
        assertEquals(Keysym.RETURN, HardwareKeys.keysym(HardwareKeys.ENTER))
        assertEquals(Keysym.LEFT, HardwareKeys.keysym(HardwareKeys.DPAD_LEFT))
        assertEquals(Keysym.F1, HardwareKeys.keysym(HardwareKeys.F1))
        assertEquals(Keysym.F1 + 11, HardwareKeys.keysym(HardwareKeys.F12))
        assertNull(HardwareKeys.keysym(HardwareKeys.META_LEFT))
        assertTrue(HardwareKeys.isModifier(HardwareKeys.CAPS_LOCK))
        assertFalse(HardwareKeys.isModifier(HardwareKeys.TAB))
        assertEquals(
            setOf(ModifierKey.COMMAND, ModifierKey.OPTION),
            HardwareKeys.modifiers(HardwareKeys.META_META_ON or HardwareKeys.META_ALT_ON),
        )
        assertEquals(setOf(ModifierKey.SHIFT, ModifierKey.CONTROL), HardwareKeys.modifiers(0x1001))
        assertTrue(HardwareKeys.isShortcut(HardwareKeys.META_CTRL_ON))
        assertFalse(HardwareKeys.isShortcut(HardwareKeys.META_SHIFT_ON or HardwareKeys.META_ALT_ON))
    }
}
