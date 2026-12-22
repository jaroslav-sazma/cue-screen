package app.cue.screen.ui

import org.junit.jupiter.api.Assertions.assertArrayEquals
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.params.ParameterizedTest
import org.junit.jupiter.params.provider.ValueSource

class Utf8Test {

    @ParameterizedTest
    @ValueSource(strings = ["", "secret", "Žluťoučký kůň", "日本語", "😀 emoji", "lone \uD800 surrogate"])
    fun `a field's text encodes as a String would`(text: String) {
        val expected = text.toByteArray(Charsets.UTF_8)
        assertArrayEquals(expected, utf8(StringBuilder(text)))
        assertEquals(expected.size, utf8Length(text))
    }
}
