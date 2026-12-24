package app.cue.screen.ui

import androidx.activity.BackEventCompat
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import app.cue.screen.R
import app.cue.screen.designsystem.Spacing
import app.cue.screen.screencore.ConnectRequest

// The questions the session screen asks.

// A Back without an edge comes from a key, a mouse or the navigation bar's button; a keyboard sends
// one for Meta-Backspace, Meta-Left and an Escape nothing took. The flow leaves out the start's
// event: a swipe's edge comes with the progress the system sends right after it, a key sends none.
@Composable
internal fun SessionBack(onSwipe: () -> Unit, onOther: () -> Unit) {
    PredictiveBackHandler { progress ->
        var swiped = false
        progress.collect { swiped = swiped || it.swipeEdge != BackEventCompat.EDGE_NONE }
        if (swiped) onSwipe() else onOther()
    }
}

@Composable
internal fun DisconnectDialog(onAnswer: (Boolean) -> Unit) {
    AlertDialog(
        onDismissRequest = { onAnswer(false) },
        title = { Text(stringResource(R.string.session_disconnect_title)) },
        dismissButton = { TextButton(onClick = { onAnswer(false) }) { Text(stringResource(R.string.cancel)) } },
        confirmButton = { TextButton(onClick = { onAnswer(true) }) { Text(stringResource(R.string.disconnect)) } },
    )
}

// The field is cleared whenever the app leaves the screen, so that no typed password waits in the
// background; going back or Cancel gives the session up, a tap outside does nothing.
@Composable
internal fun PasswordPrompt(user: String, host: String, onConnect: (ByteArray) -> Unit, onCancel: () -> Unit) {
    val password = remember { TextFieldState() }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { password.clearText() }
    fun connect() {
        val typed = utf8(password.text)
        password.clearText()
        onConnect(typed)
    }
    AlertDialog(
        onDismissRequest = onCancel,
        title = { Text(stringResource(R.string.reconnect_title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Spacing.item)) {
                Text(stringResource(R.string.reconnect_message, user, host))
                PasswordField(state = password, onDone = ::connect)
            }
        },
        dismissButton = { TextButton(onClick = onCancel) { Text(stringResource(R.string.cancel)) } },
        confirmButton = { TextButton(onClick = ::connect) { Text(stringResource(R.string.connect)) } },
        properties = DialogProperties(dismissOnClickOutside = false),
    )
}

// A favourite's account without a saved password asks for it before connecting; one that saves its
// password keeps it once the Mac accepts it. Nothing typed outlives the prompt: going back, Cancel or
// leaving the app clears the field.
@Composable
internal fun ConnectPrompt(
    user: String,
    mac: String,
    saves: Boolean,
    ownSession: Boolean,
    onConnect: (ByteArray) -> Unit,
    onCancel: () -> Unit,
) {
    val password = remember { TextFieldState() }
    var tooLong by remember { mutableStateOf(false) }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { password.clearText() }
    fun connect() {
        tooLong = ownSession && utf8Length(password.text) > ConnectRequest.MAX_OWN_SESSION_BYTES
        if (tooLong) return
        val typed = utf8(password.text)
        password.clearText()
        onConnect(typed)
    }
    AlertDialog(
        onDismissRequest = onCancel,
        title = { Text(stringResource(R.string.prompt_title, mac)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Spacing.item)) {
                Text(stringResource(if (saves) R.string.prompt_message_saves else R.string.prompt_message, user))
                PasswordField(
                    state = password,
                    onDone = ::connect,
                    supportingText = if (tooLong) {
                        { Text(stringResource(R.string.problem_password_too_long_for_own_session)) }
                    } else {
                        null
                    },
                    isError = tooLong,
                )
            }
        },
        dismissButton = {
            TextButton(onClick = {
                password.clearText()
                onCancel()
            }) { Text(stringResource(R.string.cancel)) }
        },
        confirmButton = { TextButton(onClick = ::connect) { Text(stringResource(R.string.connect)) } },
        properties = DialogProperties(dismissOnClickOutside = false),
    )
}

// Trusting takes a tap of its own; going back, tapping outside or Cancel refuse the key, and
// neither the user name nor the password goes to the Mac.
@Composable
internal fun TrustKeyDialog(address: String, fingerprint: String, onAnswer: (Boolean) -> Unit) {
    AlertDialog(
        onDismissRequest = { onAnswer(false) },
        title = { Text(stringResource(R.string.trust_title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Spacing.item)) {
                Text(stringResource(R.string.trust_message, address))
                Text(fingerprint, fontFamily = FontFamily.Monospace, style = MaterialTheme.typography.bodySmall)
            }
        },
        dismissButton = { TextButton(onClick = { onAnswer(false) }) { Text(stringResource(R.string.cancel)) } },
        confirmButton = { TextButton(onClick = { onAnswer(true) }) { Text(stringResource(R.string.trust)) } },
    )
}
