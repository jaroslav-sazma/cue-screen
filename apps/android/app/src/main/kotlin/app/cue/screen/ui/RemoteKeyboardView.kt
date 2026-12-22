package app.cue.screen.ui

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Rect
import android.text.Editable
import android.text.InputType
import android.text.Selection
import android.text.SpannableStringBuilder
import android.view.KeyEvent
import android.view.View
import android.view.WindowInsets
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import android.view.inputmethod.TextAttribute
import kotlin.math.max
import kotlin.math.min

// The view the keyboard types into. It shows nothing: what is typed goes to the Mac, and while the
// keyboard composes a word, the session shows it beside the keyboard. The keyboard is asked for
// plain text without suggestions, never in full screen, and to learn nothing from what is typed,
// which may be a password. Key events, of a hardware keyboard or of the keyboard on the screen,
// go to SessionKeyboard; when the view or its window loses the focus, the keys it holds go up, as
// no key-up may reach it. TalkBack skips the view, which lies under the keyboard's button and
// would read as an empty field: the button opens the keyboard, which reads its keys as it does in
// any app.
@SuppressLint("ViewConstructor")
internal class RemoteKeyboardView(context: Context, private val keyboard: SessionKeyboard) : View(context) {

    private val methods = context.getSystemService(InputMethodManager::class.java)
    private var connection: RemoteInputConnection? = null

    init {
        isFocusable = true
        isFocusableInTouchMode = true
        defaultFocusHighlightEnabled = false
        importantForAutofill = IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    fun showKeyboard() {
        requestFocus()
        windowInsetsController?.show(WindowInsets.Type.ime())
    }

    fun commitComposing() {
        connection?.commitComposing()
    }

    override fun onCheckIsTextEditor(): Boolean = true

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection {
        outAttrs.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS or
            InputType.TYPE_TEXT_FLAG_MULTI_LINE
        outAttrs.imeOptions = EditorInfo.IME_ACTION_NONE or EditorInfo.IME_FLAG_NO_ENTER_ACTION or
            EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_FULLSCREEN or
            EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
        outAttrs.initialSelStart = 0
        outAttrs.initialSelEnd = 0
        outAttrs.setInitialSurroundingText("")
        connection?.close()
        return RemoteInputConnection(this, keyboard).also { connection = it }
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean =
        keyboard.keyDown(event) || super.onKeyDown(keyCode, event)

    override fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean =
        keyboard.keyUp(event) || super.onKeyUp(keyCode, event)

    override fun onFocusChanged(gainFocus: Boolean, direction: Int, previouslyFocusedRect: Rect?) {
        super.onFocusChanged(gainFocus, direction, previouslyFocusedRect)
        if (!gainFocus) keyboard.release()
    }

    override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
        super.onWindowFocusChanged(hasWindowFocus)
        if (!hasWindowFocus) keyboard.release()
    }

    // Text changed behind the keyboard's back: it starts again with an empty field.
    fun restart() {
        connection?.close()
        connection = null
        methods.restartInput(this)
    }

    fun report(selectionStart: Int, selectionEnd: Int, composingStart: Int, composingEnd: Int) {
        methods.updateSelection(this, selectionStart, selectionEnd, composingStart, composingEnd)
    }
}

// The keyboard's side of the field: a small shadow of it, which never holds more than the word
// being composed. Committed text goes to the Mac at once and leaves the shadow, so that the
// keyboard never sees text it could rewrite there, and the keyboard is told the field is empty
// again; a delete of what lies before the field's start is that many BackSpaces on the Mac, and of
// what lies after it that many Deletes. The composing text stays here until the keyboard commits
// it, unless a modifier is on, which goes with the very next character, or the session needs it
// sent first: then it goes as it is, and the keyboard starts again. A connection the view has
// replaced does nothing.
@Suppress("TooManyFunctions") // the calls of InputConnection that edit
private class RemoteInputConnection(
    private val view: RemoteKeyboardView,
    private val keyboard: SessionKeyboard,
) : BaseInputConnection(view, true) {

    private val shadow: Editable = SpannableStringBuilder().also { Selection.setSelection(it, 0) }
    private var batch = 0
    private var quiet = 0
    private var open = true

    override fun getEditable(): Editable = shadow

    fun close() {
        open = false
    }

    override fun beginBatchEdit(): Boolean {
        if (!open) return false
        batch++
        return true
    }

    override fun endBatchEdit(): Boolean {
        if (batch > 0) batch--
        if (batch == 0) report()
        return batch > 0
    }

    override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
        if (!open) return false
        quietly { super.commitText(text, newCursorPosition) }
        sendCommitted()
        return true
    }

    override fun commitText(text: CharSequence, newCursorPosition: Int, textAttribute: TextAttribute?): Boolean =
        commitText(text, newCursorPosition)

    override fun setComposingText(text: CharSequence?, newCursorPosition: Int): Boolean {
        if (!open) return false
        quietly { super.setComposingText(text, newCursorPosition) }
        if (keyboard.isModified) commitComposing() else report()
        return true
    }

    override fun setComposingText(text: CharSequence, newCursorPosition: Int, textAttribute: TextAttribute?): Boolean =
        setComposingText(text, newCursorPosition)

    override fun setComposingRegion(start: Int, end: Int): Boolean {
        if (!open) return false
        quietly { super.setComposingRegion(start, end) }
        report()
        return true
    }

    override fun finishComposingText(): Boolean {
        if (!open) return false
        quietly { super.finishComposingText() }
        sendCommitted()
        return true
    }

    override fun replaceText(
        start: Int,
        end: Int,
        text: CharSequence,
        newCursorPosition: Int,
        textAttribute: TextAttribute?,
    ): Boolean {
        if (!open) return false
        quietly { super.replaceText(start, end, text, newCursorPosition, textAttribute) }
        sendCommitted()
        return true
    }

    override fun setSelection(start: Int, end: Int): Boolean {
        if (!open) return false
        quietly { super.setSelection(start, end) }
        report()
        return true
    }

    override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
        if (!open) return false
        val (start, end) = editRange()
        val before = max(beforeLength, 0)
        val after = max(afterLength, 0)
        val localBefore = min(before, start)
        val localAfter = min(after, shadow.length - end)
        quietly { super.deleteSurroundingText(before, after) }
        deleteOnMac(before - localBefore, after - localAfter)
        return true
    }

    override fun deleteSurroundingTextInCodePoints(beforeLength: Int, afterLength: Int): Boolean {
        if (!open) return false
        val (start, end) = editRange()
        val before = max(beforeLength, 0)
        val after = max(afterLength, 0)
        val localBefore = min(before, Character.codePointCount(shadow, 0, start))
        val localAfter = min(after, Character.codePointCount(shadow, end, shadow.length))
        quietly { super.deleteSurroundingTextInCodePoints(before, after) }
        deleteOnMac(before - localBefore, after - localAfter)
        return true
    }

    override fun sendKeyEvent(event: KeyEvent): Boolean = open && super.sendKeyEvent(event)

    override fun closeConnection() {
        if (open) {
            removeComposingSpans(shadow)
            sendCommitted()
            open = false
        }
        super.closeConnection()
    }

    fun commitComposing() {
        if (!open || getComposingSpanStart(shadow) < 0) return
        removeComposingSpans(shadow)
        sendCommitted()
        view.restart()
    }

    // As BaseInputConnection deletes: around the selection, and around the composing text rather
    // than inside it.
    private fun editRange(): Pair<Int, Int> {
        var start = Selection.getSelectionStart(shadow).coerceAtLeast(0)
        var end = Selection.getSelectionEnd(shadow).coerceAtLeast(0)
        if (start > end) start = end.also { end = start }
        val composingStart = getComposingSpanStart(shadow)
        val composingEnd = getComposingSpanEnd(shadow)
        if (composingStart >= 0 && composingEnd >= 0) {
            start = min(start, min(composingStart, composingEnd))
            end = max(end, max(composingStart, composingEnd))
        }
        return start to end
    }

    private fun deleteOnMac(backspaces: Int, deletes: Int) {
        keyboard.backspaces(backspaces)
        keyboard.forwardDeletes(deletes)
        report()
    }

    // What lies before the composing text, or all of it without one, goes to the Mac.
    private fun sendCommitted() {
        val composingStart = getComposingSpanStart(shadow)
        val composingEnd = getComposingSpanEnd(shadow)
        val committed = if (composingStart >= 0) min(composingStart, composingEnd) else shadow.length
        if (committed > 0) {
            val text = shadow.subSequence(0, committed).toString()
            shadow.delete(0, committed)
            keyboard.type(text)
        }
        report()
    }

    // BaseInputConnection batches its own edits, and the end of such a batch would report a
    // state the call that made it is about to change.
    private inline fun <T> quietly(edit: () -> T): T {
        quiet++
        try {
            return edit()
        } finally {
            quiet--
        }
    }

    private fun report() {
        if (batch > 0 || quiet > 0 || !open) return
        val composingStart = getComposingSpanStart(shadow)
        val composingEnd = getComposingSpanEnd(shadow)
        val composing = if (composingStart >= 0) {
            shadow.subSequence(min(composingStart, composingEnd), max(composingStart, composingEnd)).toString()
        } else {
            ""
        }
        keyboard.showComposing(composing)
        view.report(
            Selection.getSelectionStart(shadow),
            Selection.getSelectionEnd(shadow),
            composingStart,
            composingEnd,
        )
    }
}
