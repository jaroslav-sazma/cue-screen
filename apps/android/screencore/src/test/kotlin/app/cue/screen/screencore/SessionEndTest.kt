package app.cue.screen.screencore

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class SessionEndTest {

    @Test
    fun `codes map as the macOS app maps them`() {
        val expected = mapOf(
            CueEnd.DISCONNECTED to SessionEnd.DISCONNECTED,
            CueEnd.UNSUPPORTED_SERVER to SessionEnd.INCOMPATIBLE,
            CueEnd.SERVER_REFUSED to SessionEnd.DECLINED,
            CueEnd.UNSUPPORTED_SECURITY to SessionEnd.INCOMPATIBLE,
            CueEnd.PINNED_KEY_MISMATCH to SessionEnd.KEY_CHANGED,
            CueEnd.AUTHENTICATION_FAILED to SessionEnd.WRONG_CREDENTIALS,
            CueEnd.ACCESS_DENIED to SessionEnd.NOT_PERMITTED,
            CueEnd.SERVER_NOT_AUTHENTICATED to SessionEnd.NOT_THE_MAC,
            CueEnd.SESSION_REFUSED to SessionEnd.DECLINED,
            CueEnd.UNREQUESTED_REKEY to SessionEnd.MISUNDERSTOOD,
            CueEnd.INVALID_INPUT to SessionEnd.FAILED,
            CueEnd.CLOSED_DURING_LOGIN to SessionEnd.CONNECTION_LOST,
            CueEnd.PROTOCOL to SessionEnd.MISUNDERSTOOD,
            CueEnd.FAILED to SessionEnd.FAILED,
            CueEnd.SESSION_NOT_OFFERED to SessionEnd.NOT_OFFERED,
            CueEnd.RECORD_LIMIT to SessionEnd.FAILED,
            CueEnd.UNREACHABLE to SessionEnd.UNREACHABLE,
            CueEnd.TIMED_OUT to SessionEnd.TIMED_OUT,
            CueEnd.CLOSED to SessionEnd.CONNECTION_LOST,
            CueEnd.NETWORK to SessionEnd.CONNECTION_LOST,
            CueEnd.KEY_REJECTED to SessionEnd.KEY_NOT_TRUSTED,
            CueEnd.BACKLOG to SessionEnd.FELL_BEHIND,
            CueEnd.INTERNAL to SessionEnd.INTERNAL_ERROR,
            CueEnd.SESSION_ENDED to SessionEnd.ENDED_AT_THE_MAC,
            CueEnd.NOT_FOUND to SessionEnd.NOT_FOUND,
            999 to SessionEnd.FAILED,
        )
        expected.forEach { (code, end) -> assertEquals(end, SessionEnd.of(code), "code $code") }
    }

    @Test
    fun `only an end the user did not bring about is an error`() {
        assertFalse(SessionEnd.DISCONNECTED.isError)
        assertFalse(SessionEnd.KEY_NOT_TRUSTED.isError)
        assertTrue(SessionEnd.KEY_CHANGED.isError)
        assertTrue(SessionEnd.UNREACHABLE.mayBeLocalNetwork)
        assertFalse(SessionEnd.WRONG_CREDENTIALS.mayBeLocalNetwork)
    }
}
