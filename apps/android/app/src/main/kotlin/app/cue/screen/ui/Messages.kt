package app.cue.screen.ui

import androidx.annotation.StringRes
import app.cue.screen.R
import app.cue.screen.screencore.ConnectRequest.Problem
import app.cue.screen.screencore.SessionEnd
import app.cue.screen.session.ConnectionState

@get:StringRes
val SessionEnd.message: Int
    get() = when (this) {
        SessionEnd.DISCONNECTED -> R.string.end_disconnected
        SessionEnd.WRONG_CREDENTIALS -> R.string.end_wrong_credentials
        SessionEnd.NOT_PERMITTED -> R.string.end_not_permitted
        SessionEnd.KEY_CHANGED -> R.string.end_key_changed
        SessionEnd.KEY_NOT_TRUSTED -> R.string.end_key_not_trusted
        SessionEnd.NOT_THE_MAC -> R.string.end_not_the_mac
        SessionEnd.UNREACHABLE -> R.string.end_unreachable
        SessionEnd.NOT_FOUND -> R.string.end_not_found
        SessionEnd.TIMED_OUT -> R.string.end_timed_out
        SessionEnd.DECLINED -> R.string.end_declined
        SessionEnd.NOT_OFFERED -> R.string.end_not_offered
        SessionEnd.ENDED_AT_THE_MAC -> R.string.end_ended_at_the_mac
        SessionEnd.CONNECTION_LOST -> R.string.end_connection_lost
        SessionEnd.INCOMPATIBLE -> R.string.end_incompatible
        SessionEnd.MISUNDERSTOOD -> R.string.end_misunderstood
        SessionEnd.FELL_BEHIND -> R.string.end_fell_behind
        SessionEnd.INTERNAL_ERROR -> R.string.end_internal_error
        SessionEnd.FAILED -> R.string.end_failed
    }

@get:StringRes
val Problem.message: Int
    get() = when (this) {
        Problem.NO_HOST -> R.string.problem_no_host
        Problem.INVALID_HOST -> R.string.problem_invalid_host
        Problem.INVALID_PORT -> R.string.problem_invalid_port
        Problem.NO_USER -> R.string.problem_no_user
        Problem.USER_TOO_LONG -> R.string.problem_user_too_long
        Problem.USER_TOO_LONG_FOR_OWN_SESSION -> R.string.problem_user_too_long_for_own_session
        Problem.PASSWORD_TOO_LONG_FOR_OWN_SESSION -> R.string.problem_password_too_long_for_own_session
    }

@StringRes
fun ConnectionState.message(ownSession: Boolean): Int = when (this) {
    ConnectionState.WAKING -> R.string.state_waking
    ConnectionState.CONNECTING -> R.string.state_connecting
    ConnectionState.LOGGING_IN -> if (ownSession) R.string.state_logging_in_own else R.string.state_logging_in
    ConnectionState.AWAITING_APPROVAL -> R.string.state_awaiting_approval
    ConnectionState.RECONNECTING -> R.string.state_logging_in_own
    ConnectionState.STREAMING -> R.string.state_streaming
    ConnectionState.NOT_RESPONDING -> R.string.state_not_responding
}
