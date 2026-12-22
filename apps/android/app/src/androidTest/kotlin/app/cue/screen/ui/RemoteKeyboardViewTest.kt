package app.cue.screen.ui

import android.view.KeyEvent
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import app.cue.screen.screencore.InputCommand
import app.cue.screen.screencore.InputCommand.Key
import app.cue.screen.screencore.Keysym
import app.cue.screen.screencore.Latch
import app.cue.screen.screencore.ModifierKey
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

// The keyboard's field as a keyboard app drives it, on the main thread as the system calls it:
// only committed text reaches the Mac, composing text waits, deletes beyond the field are keys.
@RunWith(AndroidJUnit4::class)
class RemoteKeyboardViewTest {

    private val sent = mutableListOf<InputCommand>()
    private lateinit var keyboard: SessionKeyboard
    private lateinit var view: RemoteKeyboardView

    private fun tap(keysym: Int) = listOf(Key(keysym, true), Key(keysym, false))

    private fun text(text: String) = text.codePoints().toArray().flatMap { tap(Keysym.of(it)!!) }

    private fun onMain(block: (InputConnection) -> Unit) {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            keyboard = SessionKeyboard { sent += it }
            view = RemoteKeyboardView(InstrumentationRegistry.getInstrumentation().targetContext, keyboard)
            keyboard.view = view
            block(view.onCreateInputConnection(EditorInfo()))
        }
    }

    @Test
    fun theFieldAsksForPlainTextThatTheKeyboardDoesNotLearn() {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val info = EditorInfo()
            RemoteKeyboardView(InstrumentationRegistry.getInstrumentation().targetContext, SessionKeyboard {})
                .onCreateInputConnection(info)
            assertEquals(0xa0001, info.inputType)
            assertTrue(info.imeOptions and EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING != 0)
            assertTrue(info.imeOptions and EditorInfo.IME_FLAG_NO_EXTRACT_UI != 0)
            assertTrue(info.imeOptions and EditorInfo.IME_FLAG_NO_FULLSCREEN != 0)
            assertTrue(info.imeOptions and EditorInfo.IME_FLAG_NO_ENTER_ACTION != 0)
        }
    }

    @Test
    fun committedTextGoesAtOnceAndLeavesTheFieldEmpty() = onMain { connection ->
        connection.commitText("Ahoj čau", 1)
        assertEquals(text("Ahoj čau"), sent)
        assertEquals("", connection.getTextBeforeCursor(100, 0).toString())
        assertEquals("", keyboard.composing)
    }

    @Test
    fun composingTextWaitsUntilItIsCommitted() = onMain { connection ->
        connection.setComposingText("zdr", 1)
        connection.setComposingText("zdravím", 1)
        assertEquals(emptyList<InputCommand>(), sent)
        assertEquals("zdravím", keyboard.composing)
        connection.commitText("zdraví ", 1)
        assertEquals(text("zdraví "), sent)
        assertEquals("", keyboard.composing)
        sent.clear()
        connection.setComposingText("にほん", 1)
        connection.finishComposingText()
        assertEquals(text("にほん"), sent)
    }

    @Test
    fun deletesBeyondTheFieldAreBackSpacesAndDeletes() = onMain { connection ->
        connection.deleteSurroundingText(2, 1)
        assertEquals(tap(Keysym.BACKSPACE) + tap(Keysym.BACKSPACE) + tap(Keysym.DELETE), sent)
        sent.clear()
        connection.setComposingText("ab", 1)
        connection.deleteSurroundingText(1, 0)
        assertEquals("the composing text is not counted", tap(Keysym.BACKSPACE), sent)
        assertEquals("ab", keyboard.composing)
        sent.clear()
        connection.deleteSurroundingTextInCodePoints(1, 0)
        assertEquals(tap(Keysym.BACKSPACE), sent)
    }

    @Test
    fun aModifierTakesTheVeryNextCharacterEvenWhileComposing() = onMain { connection ->
        keyboard.tap(ModifierKey.COMMAND)
        connection.setComposingText("C", 1)
        assertEquals(listOf(Key(Keysym.SUPER_L, true)) + tap('c'.code) + Key(Keysym.SUPER_L, false), sent)
        assertEquals("", keyboard.composing)
        assertFalse("the connection was replaced", connection.commitText("x", 1))
    }

    @Test
    fun aClickOrABarKeyFirstSendsWhatIsComposed() = onMain { connection ->
        connection.setComposingText("abc", 1)
        keyboard.key(Keysym.LEFT)
        assertEquals(text("abc") + tap(Keysym.LEFT), sent)
        assertFalse("the keyboard starts again", connection.setComposingText("abcd", 1))
        assertEquals(text("abc") + tap(Keysym.LEFT), sent)
    }

    @Test
    fun keyEventsOfTheKeyboardAndOfAHardwareKeyboard() = onMain { _ ->
        view.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_DEL))
        view.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_DEL))
        view.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ENTER))
        assertEquals(tap(Keysym.BACKSPACE) + tap(Keysym.RETURN), sent)
        sent.clear()
        val control = KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON
        view.dispatchKeyEvent(KeyEvent(0, 0, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_CTRL_LEFT, 0, control))
        view.dispatchKeyEvent(KeyEvent(0, 0, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_C, 0, control))
        view.dispatchKeyEvent(KeyEvent(0, 0, KeyEvent.ACTION_UP, KeyEvent.KEYCODE_CTRL_LEFT, 0, 0))
        assertEquals(
            listOf(Key(Keysym.CONTROL_L, true)) + tap('c'.code) + Key(Keysym.CONTROL_L, false),
            sent,
        )
        sent.clear()
        assertFalse("Back is the system's", view.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_BACK)))
        assertEquals(emptyList<InputCommand>(), sent)
    }

    @Test
    fun aHardwareModifierGoesUpWithItsKeyEvenIfTheKeyUpStillReportsIt() = onMain { _ ->
        // Only the left key's bit, which normalizing turns into Shift's own.
        val shift = KeyEvent.META_SHIFT_LEFT_ON
        view.dispatchKeyEvent(KeyEvent(0, 0, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_SHIFT_LEFT, 0, shift))
        view.dispatchKeyEvent(KeyEvent(0, 0, KeyEvent.ACTION_UP, KeyEvent.KEYCODE_SHIFT_LEFT, 0, shift))
        assertEquals(listOf(Key(Keysym.SHIFT_L, true), Key(Keysym.SHIFT_L, false)), sent)
        sent.clear()
        val meta = KeyEvent.META_META_ON or KeyEvent.META_META_LEFT_ON
        view.dispatchKeyEvent(KeyEvent(0, 0, KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_META_LEFT, 0, meta))
        val canceled = KeyEvent(0, 0, KeyEvent.ACTION_UP, KeyEvent.KEYCODE_TAB, 0, meta, 0, 0, KeyEvent.FLAG_CANCELED)
        view.dispatchKeyEvent(canceled)
        assertEquals("a cancelled event lets go", listOf(Key(Keysym.SUPER_L, true), Key(Keysym.SUPER_L, false)), sent)
    }

    @Test
    fun losingTheWindowsFocusLetsGoOfEverything() = onMain { _ ->
        keyboard.lock(ModifierKey.COMMAND)
        view.onWindowFocusChanged(false)
        assertEquals(listOf(Key(Keysym.SUPER_L, true), Key(Keysym.SUPER_L, false)), sent)
        assertEquals(Latch.OFF, keyboard.latches[ModifierKey.COMMAND])
    }
}
