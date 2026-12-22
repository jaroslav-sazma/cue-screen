package app.cue.screen.screencore

import org.junit.jupiter.api.Assertions.assertArrayEquals
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Test

class KnownKeysTest {

    @Test
    fun `a fingerprint is the key in hex after SHA256 and reads back`() {
        val key = ByteArray(32) { (it * 9 - 100).toByte() }
        val fingerprint = KnownKeys.fingerprint(key)
        assertEquals("SHA256:9ca5aeb7", fingerprint.take(15))
        assertEquals(7 + 64, fingerprint.length)
        assertArrayEquals(key, KnownKeys.key(fingerprint))
        assertArrayEquals(key, KnownKeys.key("SHA256:" + fingerprint.drop(7).uppercase()))
    }

    @Test
    fun `anything else is no fingerprint`() {
        assertNull(KnownKeys.key("SHA256:" + "0".repeat(63)))
        assertNull(KnownKeys.key("SHA1:" + "0".repeat(64)))
        assertNull(KnownKeys.key("SHA256:" + "g".repeat(64)))
        assertNull(KnownKeys.key("SHA256:" + "٣".repeat(64)))
    }

    @Test
    fun `hosts fold their ASCII letters and lose trailing dots`() {
        assertEquals("mac.local", KnownKeys.normalizedHost("Mac.LOCAL."))
        assertEquals("Ünï.local", KnownKeys.normalizedHost("Ünï.local"))
    }
}
