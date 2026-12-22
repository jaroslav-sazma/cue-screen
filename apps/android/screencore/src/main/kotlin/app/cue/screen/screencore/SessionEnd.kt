package app.cue.screen.screencore

// Why a session ended, from the code of CueEnd: what the app tells the user in plain words.
enum class SessionEnd {
    DISCONNECTED,
    WRONG_CREDENTIALS,
    NOT_PERMITTED,
    KEY_CHANGED,
    KEY_NOT_TRUSTED,
    NOT_THE_MAC,
    UNREACHABLE,
    NOT_FOUND,
    TIMED_OUT,
    DECLINED,
    NOT_OFFERED,
    ENDED_AT_THE_MAC,
    CONNECTION_LOST,
    INCOMPATIBLE,
    MISUNDERSTOOD,
    FELL_BEHIND,
    INTERNAL_ERROR,
    FAILED,
    ;

    // Worth a message: the user did not end the session.
    val isError: Boolean get() = this != DISCONNECTED && this != KEY_NOT_TRUSTED

    // The failures a missing local network permission explains: Android answers a blocked
    // connection with a timeout, and a blocked lookup of a .local name with no address.
    val mayBeLocalNetwork: Boolean get() = this == UNREACHABLE || this == TIMED_OUT || this == NOT_FOUND

    companion object {
        private val byCode = mapOf(
            CueEnd.DISCONNECTED to DISCONNECTED,
            CueEnd.UNSUPPORTED_SERVER to INCOMPATIBLE,
            CueEnd.UNSUPPORTED_SECURITY to INCOMPATIBLE,
            CueEnd.SERVER_REFUSED to DECLINED,
            CueEnd.SESSION_REFUSED to DECLINED,
            CueEnd.PINNED_KEY_MISMATCH to KEY_CHANGED,
            CueEnd.AUTHENTICATION_FAILED to WRONG_CREDENTIALS,
            CueEnd.ACCESS_DENIED to NOT_PERMITTED,
            CueEnd.SERVER_NOT_AUTHENTICATED to NOT_THE_MAC,
            CueEnd.UNREQUESTED_REKEY to MISUNDERSTOOD,
            CueEnd.PROTOCOL to MISUNDERSTOOD,
            CueEnd.CLOSED_DURING_LOGIN to CONNECTION_LOST,
            CueEnd.CLOSED to CONNECTION_LOST,
            CueEnd.NETWORK to CONNECTION_LOST,
            CueEnd.SESSION_NOT_OFFERED to NOT_OFFERED,
            CueEnd.UNREACHABLE to UNREACHABLE,
            CueEnd.TIMED_OUT to TIMED_OUT,
            CueEnd.KEY_REJECTED to KEY_NOT_TRUSTED,
            CueEnd.BACKLOG to FELL_BEHIND,
            CueEnd.INTERNAL to INTERNAL_ERROR,
            CueEnd.SESSION_ENDED to ENDED_AT_THE_MAC,
            CueEnd.NOT_FOUND to NOT_FOUND,
        )

        fun of(code: Int): SessionEnd = byCode[code] ?: FAILED
    }
}
