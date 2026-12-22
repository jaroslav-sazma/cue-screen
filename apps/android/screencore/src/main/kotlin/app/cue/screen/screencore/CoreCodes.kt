package app.cue.screen.screencore

// The constants of core/crates/ffi/include/cue_ffi.h that the JVM interface shares, which
// CoreCodesTest holds to the header. Unsigned values travel bit for bit in an Int.

object CueAbi {
    const val VERSION = 3
    const val KEY_LEN = 32
    const val ALL_DISPLAYS = -1
}

// A mask of buttons, as the Mac reads CGMouseButton numbers: right is bit 1.
object CueButton {
    const val LEFT = 0x01
    const val RIGHT = 0x02
    const val MIDDLE = 0x04
}

object CueGestureSeries {
    const val SCROLL = 6
}

object CueSession {
    const val OWN = 0
    const val CONSOLE = 1
}

object CueQuality {
    const val FULL = 1
    const val ADAPTIVE = 2
}

object CueDisplaySelection {
    const val UNCHANGED = 0
    const val MAIN = 1
    const val ALL = 2
    const val ONE = 3
}

object CueState {
    const val CONNECTING = 1
    const val LOGGING_IN = 2
    const val AWAITING_APPROVAL = 3
    const val RECONNECTING = 4
    const val STREAMING = 5
    const val NOT_RESPONDING = 6
}

object CueKeyVerdict {
    const val REJECT = 0
    const val ACCEPT = 1
    const val DEFER = 2
}

object CueResult {
    const val OK = 0
    const val INVALID_ARGUMENT = 1
    const val NOT_CONNECTED = 2
    const val UNSUPPORTED = 3
    const val FAILED = 4
}

object CueEnd {
    const val DISCONNECTED = 0
    const val UNSUPPORTED_SERVER = 1
    const val SERVER_REFUSED = 2
    const val UNSUPPORTED_SECURITY = 3
    const val PINNED_KEY_MISMATCH = 4
    const val AUTHENTICATION_FAILED = 5
    const val ACCESS_DENIED = 6
    const val SERVER_NOT_AUTHENTICATED = 7
    const val SESSION_REFUSED = 8
    const val UNREQUESTED_REKEY = 9
    const val INVALID_INPUT = 10
    const val CLOSED_DURING_LOGIN = 11
    const val PROTOCOL = 12
    const val FAILED = 13
    const val SESSION_NOT_OFFERED = 14
    const val RECORD_LIMIT = 15
    const val UNREACHABLE = 100
    const val TIMED_OUT = 101
    const val CLOSED = 102
    const val NETWORK = 103
    const val KEY_REJECTED = 104
    const val BACKLOG = 105
    const val INTERNAL = 106
    const val SESSION_ENDED = 107
    const val NOT_FOUND = 108
}

object CueStatus {
    const val SESSION_ENDED = 1
    const val PASTEBOARD_CHANGED = 2
    const val PROMISED_DATA_WANTED = 3
    const val DISPLAYS_ASLEEP = 5
    const val DISPLAYS_AWAKE = 6
    const val CONTROL_ALLOWED = 9
    const val OBSERVE_ONLY = 10
    const val POINTER_HIDDEN = 11
    const val POINTER_SHOWN = 12
    const val BUSY_CURSOR_1 = 13
    const val BUSY_CURSOR_2 = 14
    const val USER_SESSION_CHANGED = 17
}

object CueGesturePhase {
    const val NONE = 0
    const val BEGAN = 1
    const val CHANGED = 2
    const val ENDED = 4
    const val CANCELLED = 8
    const val MAY_BEGIN = 128
}

object CueMomentumPhase {
    const val NONE = 0
    const val BEGAN = 1
    const val CHANGED = 2
    const val ENDED = 3
}
