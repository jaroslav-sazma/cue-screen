package app.cue.screen.screencore

import app.cue.screen.screencore.ConnectRequest.Checked
import app.cue.screen.screencore.ConnectRequest.Problem
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test

class ConnectRequestTest {

    private fun check(
        host: String,
        user: String = "alice",
        port: String = "",
        kind: SessionKind = SessionKind.OWN,
        password: Int = 8,
    ): Checked = ConnectRequest.check(host, port, user, kind, password)

    private fun valid(host: String, port: Int, user: String = "alice") =
        Checked.Valid(ConnectRequest(host, port, user))

    @Test
    fun `takes the default port, the port field or the one after the host`() {
        assertEquals(valid("mac.local", 5900), check(" mac.local ", " alice "))
        assertEquals(valid("mac.local", 5901), check("mac.local", port = "5901"))
        assertEquals(valid("mac.local", 5902), check("mac.local:5902", port = "5901"))
        assertEquals(valid("fe80::1%wlan0", 5903), check("[fe80::1%wlan0]:5903"))
        assertEquals(valid("fe80::1", 5900), check("fe80::1"))
        assertEquals(valid("::1", 5900), check("[::1]"))
    }

    @Test
    fun `names what is missing or wrong`() {
        assertEquals(Checked.Invalid(Problem.NO_HOST), check(" "))
        assertEquals(Checked.Invalid(Problem.NO_USER), check("mac.local", user = " "))
        assertEquals(Checked.Invalid(Problem.INVALID_PORT), check("mac.local:0"))
        assertEquals(Checked.Invalid(Problem.INVALID_PORT), check("mac.local:x"))
        assertEquals(Checked.Invalid(Problem.INVALID_PORT), check("mac.local:"))
        assertEquals(Checked.Invalid(Problem.INVALID_PORT), check("[::1]x"))
        assertEquals(Checked.Invalid(Problem.INVALID_PORT), check("mac.local", port = "65536"))
        assertEquals(Checked.Invalid(Problem.INVALID_PORT), check("mac.local", port = "-1"))
        assertEquals(Checked.Invalid(Problem.INVALID_HOST), check("#mac"))
        assertEquals(Checked.Invalid(Problem.INVALID_HOST), check("my mac"))
        assertEquals(Checked.Invalid(Problem.INVALID_HOST), check("a".repeat(256)))
    }

    @Test
    fun `keeps to the protocol's limits in bytes`() {
        val longest = "a".repeat(234)
        assertEquals(valid("mac.local", 5900, longest), check("mac.local", longest, kind = SessionKind.CONSOLE))
        assertEquals(
            Checked.Invalid(Problem.USER_TOO_LONG),
            check("mac.local", longest + "a", kind = SessionKind.CONSOLE),
        )
        val accented = "é".repeat(32)
        assertEquals(Checked.Invalid(Problem.USER_TOO_LONG_FOR_OWN_SESSION), check("mac.local", accented))
        assertEquals(valid("mac.local", 5900, accented.drop(1)), check("mac.local", accented.drop(1)))
        assertEquals(Checked.Invalid(Problem.PASSWORD_TOO_LONG_FOR_OWN_SESSION), check("mac.local", password = 64))
        assertEquals(valid("mac.local", 5900), check("mac.local", kind = SessionKind.CONSOLE, password = 64))
        assertEquals(valid("mac.local", 5900), check("mac.local", password = 63))
    }

    @Test
    fun `an address alone is checked as the connect form checks it`() {
        val address = ConnectRequest::checkAddress
        assertEquals(ConnectRequest.AddressCheck.Valid("mac.local", 5901), address(" mac.local:5901 ", "5902"))
        assertEquals(ConnectRequest.AddressCheck.Valid("10.20.30.2", 5900), address("10.20.30.2", " "))
        assertEquals(ConnectRequest.AddressCheck.Invalid(Problem.NO_HOST), address(" ", ""))
        assertEquals(ConnectRequest.AddressCheck.Invalid(Problem.INVALID_HOST), address("#mac", ""))
        assertEquals(ConnectRequest.AddressCheck.Invalid(Problem.INVALID_PORT), address("mac.local:0", ""))
        assertEquals(ConnectRequest.AddressCheck.Invalid(Problem.INVALID_PORT), address("mac.local", "x"))
    }
}
