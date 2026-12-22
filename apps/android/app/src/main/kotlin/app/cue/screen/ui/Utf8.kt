package app.cue.screen.ui

import java.nio.ByteBuffer
import java.nio.CharBuffer
import java.nio.charset.CodingErrorAction
import kotlin.math.ceil

// UTF-8 straight from the field's characters into one buffer sized for the worst case, so that the
// encoder never grows it into copies it would leave behind, and that buffer is wiped. A lone
// surrogate becomes a replacement, as it would in a String.
internal fun utf8(text: CharSequence): ByteArray {
    val encoder = Charsets.UTF_8.newEncoder()
        .onMalformedInput(CodingErrorAction.REPLACE)
        .onUnmappableCharacter(CodingErrorAction.REPLACE)
    val buffer = ByteBuffer.allocate(ceil(encoder.maxBytesPerChar() * text.length.toDouble()).toInt())
    try {
        val input = CharBuffer.wrap(text)
        check(!encoder.encode(input, buffer, true).isOverflow && !encoder.flush(buffer).isOverflow)
        buffer.flip()
        return ByteArray(buffer.remaining()).also { buffer.get(it) }
    } finally {
        buffer.array().fill(0)
    }
}

internal fun utf8Length(text: CharSequence): Int = utf8(text).let { bytes -> bytes.size.also { bytes.fill(0) } }
