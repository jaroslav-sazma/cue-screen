package app.cue.screen.screencore

enum class SessionKind(val code: Int) {
    OWN(CueSession.OWN),
    CONSOLE(CueSession.CONSOLE),
}

enum class QualityChoice(val code: Int) {
    ADAPTIVE(CueQuality.ADAPTIVE),
    FULL(CueQuality.FULL),
}

// What the connect form asks for, checked before anything is sent, as on macOS.
data class ConnectRequest(val host: String, val port: Int, val user: String) {

    enum class Problem {
        NO_HOST,
        INVALID_HOST,
        INVALID_PORT,
        NO_USER,
        USER_TOO_LONG,
        USER_TOO_LONG_FOR_OWN_SESSION,
        PASSWORD_TOO_LONG_FOR_OWN_SESSION,
    }

    sealed interface Checked {
        data class Valid(val request: ConnectRequest) : Checked

        data class Invalid(val problem: Problem) : Checked
    }

    sealed interface AddressCheck {
        data class Valid(val host: String, val port: Int) : AddressCheck

        data class Invalid(val problem: Problem) : AddressCheck
    }

    companion object {
        const val DEFAULT_PORT = 5900
        const val MAX_PORT = 65_535

        // The protocol's limits, in bytes of UTF-8: the login's, and the request for a session of
        // one's own, which also caps the password.
        const val MAX_USER_BYTES = 234
        const val MAX_OWN_SESSION_BYTES = 63
        const val MAX_HOST_BYTES = 255

        fun check(host: String, port: String, user: String, kind: SessionKind, passwordBytes: Int): Checked =
            when (val address = checkAddress(host, port)) {
                is AddressCheck.Invalid -> Checked.Invalid(address.problem)
                is AddressCheck.Valid -> check(address.host, address.port, user, kind, passwordBytes)
            }

        // The host may carry its port, as host:port or [IPv6 address]:port, which then wins over
        // the port field; a blank port field is the default port.
        fun checkAddress(host: String, port: String): AddressCheck {
            val split = splitPort(host.trim())
            val chosen = split?.let { it.port ?: parsePort(port.trim()) }
            if (split == null || chosen == null) return AddressCheck.Invalid(Problem.INVALID_PORT)
            val problem = when {
                split.host.isEmpty() -> Problem.NO_HOST
                !isValidHost(split.host) || split.host.utf8Size() > MAX_HOST_BYTES -> Problem.INVALID_HOST
                else -> null
            }
            return problem?.let(AddressCheck::Invalid) ?: AddressCheck.Valid(split.host, chosen)
        }

        fun check(host: String, port: Int, rawUser: String, kind: SessionKind, passwordBytes: Int): Checked {
            val user = rawUser.trim()
            val problem = when {
                host.isEmpty() -> Problem.NO_HOST
                !isValidHost(host) || host.utf8Size() > MAX_HOST_BYTES -> Problem.INVALID_HOST
                port !in 1..MAX_PORT -> Problem.INVALID_PORT
                user.isEmpty() -> Problem.NO_USER
                user.utf8Size() > MAX_USER_BYTES -> Problem.USER_TOO_LONG
                kind == SessionKind.OWN && user.utf8Size() > MAX_OWN_SESSION_BYTES ->
                    Problem.USER_TOO_LONG_FOR_OWN_SESSION
                kind == SessionKind.OWN && passwordBytes > MAX_OWN_SESSION_BYTES ->
                    Problem.PASSWORD_TOO_LONG_FOR_OWN_SESSION
                else -> null
            }
            return problem?.let(Checked::Invalid) ?: Checked.Valid(ConnectRequest(host, port, user))
        }

        // A host becomes one field of the stored pins, so it must not split or comment one out.
        fun isValidHost(host: String): Boolean =
            host.isNotEmpty() && !host.startsWith('#') && host.none { it.isWhitespace() || it.isISOControl() }

        private fun parsePort(text: String): Int? =
            if (text.isEmpty()) DEFAULT_PORT else text.toIntOrNull()?.takeIf { it in 1..MAX_PORT }

        private class Split(val host: String, val port: Int?)

        // The host without its port, and the port it carried; null when that port is not one.
        private fun splitPort(host: String): Split? {
            val close = host.indexOf(']')
            val bracketed = host.startsWith('[') && close > 0
            val rest = when {
                bracketed -> host.substring(close + 1)
                host.count { it == ':' } == 1 -> host.substring(host.indexOf(':'))
                else -> ""
            }
            val bare = when {
                bracketed -> host.substring(1, close)
                rest.isEmpty() -> host
                else -> host.substring(0, host.length - rest.length)
            }
            val port = if (rest.isEmpty()) null else portAfterColon(rest)
            return if (rest.isNotEmpty() && port == null) null else Split(bare, port)
        }

        private fun portAfterColon(text: String): Int? =
            text.takeIf { it.startsWith(':') }?.drop(1)?.takeIf { digits -> digits.all(Char::isDigit) }
                ?.toIntOrNull()?.takeIf { it in 1..MAX_PORT }
    }
}

fun String.utf8Size(): Int = encodeToByteArray().size
