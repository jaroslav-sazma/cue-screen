package app.cue.screen.ui

import android.view.KeyEvent
import app.cue.screen.screencore.HardwareKeys
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test

// :screencore names Android's key codes and meta state bits without the SDK; these are the SDK's.
class HardwareKeysTest {

    @Test
    fun `the key codes are the SDK's`() {
        val pairs = listOf(
            HardwareKeys.DPAD_UP to KeyEvent.KEYCODE_DPAD_UP,
            HardwareKeys.DPAD_DOWN to KeyEvent.KEYCODE_DPAD_DOWN,
            HardwareKeys.DPAD_LEFT to KeyEvent.KEYCODE_DPAD_LEFT,
            HardwareKeys.DPAD_RIGHT to KeyEvent.KEYCODE_DPAD_RIGHT,
            HardwareKeys.ALT_LEFT to KeyEvent.KEYCODE_ALT_LEFT,
            HardwareKeys.ALT_RIGHT to KeyEvent.KEYCODE_ALT_RIGHT,
            HardwareKeys.SHIFT_LEFT to KeyEvent.KEYCODE_SHIFT_LEFT,
            HardwareKeys.SHIFT_RIGHT to KeyEvent.KEYCODE_SHIFT_RIGHT,
            HardwareKeys.TAB to KeyEvent.KEYCODE_TAB,
            HardwareKeys.SYM to KeyEvent.KEYCODE_SYM,
            HardwareKeys.ENTER to KeyEvent.KEYCODE_ENTER,
            HardwareKeys.DEL to KeyEvent.KEYCODE_DEL,
            HardwareKeys.PAGE_UP to KeyEvent.KEYCODE_PAGE_UP,
            HardwareKeys.PAGE_DOWN to KeyEvent.KEYCODE_PAGE_DOWN,
            HardwareKeys.ESCAPE to KeyEvent.KEYCODE_ESCAPE,
            HardwareKeys.FORWARD_DEL to KeyEvent.KEYCODE_FORWARD_DEL,
            HardwareKeys.CTRL_LEFT to KeyEvent.KEYCODE_CTRL_LEFT,
            HardwareKeys.CTRL_RIGHT to KeyEvent.KEYCODE_CTRL_RIGHT,
            HardwareKeys.CAPS_LOCK to KeyEvent.KEYCODE_CAPS_LOCK,
            HardwareKeys.META_LEFT to KeyEvent.KEYCODE_META_LEFT,
            HardwareKeys.META_RIGHT to KeyEvent.KEYCODE_META_RIGHT,
            HardwareKeys.FUNCTION to KeyEvent.KEYCODE_FUNCTION,
            HardwareKeys.MOVE_HOME to KeyEvent.KEYCODE_MOVE_HOME,
            HardwareKeys.MOVE_END to KeyEvent.KEYCODE_MOVE_END,
            HardwareKeys.F1 to KeyEvent.KEYCODE_F1,
            HardwareKeys.F12 to KeyEvent.KEYCODE_F12,
            HardwareKeys.NUMPAD_ENTER to KeyEvent.KEYCODE_NUMPAD_ENTER,
        )
        for ((ours, sdk) in pairs) assertEquals(sdk, ours)
    }

    @Test
    fun `the meta state bits are the SDK's`() {
        assertEquals(KeyEvent.META_SHIFT_ON, HardwareKeys.META_SHIFT_ON)
        assertEquals(KeyEvent.META_ALT_ON, HardwareKeys.META_ALT_ON)
        assertEquals(KeyEvent.META_CTRL_ON, HardwareKeys.META_CTRL_ON)
        assertEquals(KeyEvent.META_META_ON, HardwareKeys.META_META_ON)
    }
}
