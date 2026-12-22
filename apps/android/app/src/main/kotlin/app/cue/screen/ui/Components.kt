package app.cue.screen.ui

import android.content.ActivityNotFoundException
import android.util.Log
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ButtonGroupDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material3.Text
import androidx.compose.material3.ToggleButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.editableText
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import app.cue.screen.R
import app.cue.screen.designsystem.Spacing
import app.cue.screen.screencore.LocalHosts
import app.cue.screen.screencore.SessionEnd
import app.cue.screen.session.SessionController
import app.cue.screen.session.SessionPhase
import app.cue.screen.system.appSettingsIntent
import app.cue.screen.system.rememberLocalNetworkGranted

// Compose gives accessibility services a secure field's real text, only marked as a password; a
// mask of its length replaces it, as a platform password field gives them, for the semantics of
// an outer modifier override the field's own. Autofill still gets the text, from the field's own
// fillable data.
@Composable
fun PasswordField(
    state: TextFieldState,
    onDone: () -> Unit,
    modifier: Modifier = Modifier,
    supportingText: (@Composable () -> Unit)? = null,
    isError: Boolean = false,
) {
    OutlinedSecureTextField(
        state = state,
        modifier = modifier.semantics { editableText = AnnotatedString(PASSWORD_MASK.repeat(state.text.length)) },
        label = { Text(stringResource(R.string.field_password)) },
        supportingText = supportingText,
        isError = isError,
        keyboardOptions = KeyboardOptions(
            keyboardType = KeyboardType.Password,
            autoCorrectEnabled = false,
            imeAction = ImeAction.Done,
        ),
        onKeyboardAction = { onDone() },
    )
}

private const val PASSWORD_MASK = "\u2022"

// One of a few options, as a row of connected toggle buttons, Material 3 Expressive's segmented
// control.
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun <T> ConnectedChoice(options: List<T>, selected: T, label: @Composable (T) -> String, onSelect: (T) -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween),
    ) {
        options.forEachIndexed { index, option ->
            ToggleButton(
                checked = option == selected,
                onCheckedChange = { onSelect(option) },
                shapes = when (index) {
                    0 -> ButtonGroupDefaults.connectedLeadingButtonShapes()
                    options.lastIndex -> ButtonGroupDefaults.connectedTrailingButtonShapes()
                    else -> ButtonGroupDefaults.connectedMiddleButtonShapes()
                },
                modifier = Modifier
                    .weight(1f)
                    .semantics { role = Role.RadioButton },
            ) {
                Text(label(option), maxLines = 1)
            }
        }
    }
}

// Why the last session ended, with what can be done about it.
@Composable
fun EndNotice(ended: SessionPhase.Ended, sessions: SessionController) {
    val granted = rememberLocalNetworkGranted()
    val localNetwork = ended.end.mayBeLocalNetwork && !granted && LocalHosts.mayBeLocal(ended.target.request.host)
    val messages = listOfNotNull(
        endMessage(ended),
        stringResource(R.string.local_network_note).takeIf { localNetwork },
    )
    if (messages.isEmpty()) return
    val savedPasswordProblem = ended.savedPasswordUnreadable || ended.savedPasswordUnavailable
    val error = ended.end.isError || savedPasswordProblem
    Notice(
        messages = messages,
        error = error,
        action = when {
            ended.end == SessionEnd.KEY_CHANGED -> stringResource(R.string.forget_key) to {
                sessions.forgetKey(ended.target.request.host, ended.target.request.port)
            }
            localNetwork -> {
                val context = LocalContext.current
                stringResource(R.string.open_settings) to {
                    try {
                        context.startActivity(appSettingsIntent(context))
                    } catch (_: ActivityNotFoundException) {
                        Log.w(TAG, "The app's settings cannot be opened")
                    }
                }
            }
            else -> null
        },
    )
}

@Composable
private fun endMessage(ended: SessionPhase.Ended): String? = when {
    ended.savedPasswordRefused -> stringResource(R.string.end_saved_password_refused)
    ended.savedPasswordUnreadable -> stringResource(R.string.end_saved_password_unreadable)
    ended.savedPasswordUnavailable -> stringResource(R.string.end_saved_password_unavailable)
    ended.end == SessionEnd.FAILED -> stringResource(R.string.end_failed, ended.code)
    ended.end.isError -> stringResource(ended.end.message)
    else -> null
}

@Composable
private fun Notice(messages: List<String>, error: Boolean, action: Pair<String, () -> Unit>?) {
    val (container, content) = if (error) {
        MaterialTheme.colorScheme.errorContainer to MaterialTheme.colorScheme.onErrorContainer
    } else {
        MaterialTheme.colorScheme.secondaryContainer to MaterialTheme.colorScheme.onSecondaryContainer
    }
    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = container, contentColor = content),
    ) {
        Column(
            modifier = Modifier.padding(Spacing.screen),
            verticalArrangement = Arrangement.spacedBy(Spacing.item),
        ) {
            messages.forEach { Text(it, style = MaterialTheme.typography.bodyMedium) }
            action?.let { (label, onClick) -> NoticeButton(label, content, onClick) }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun NoticeButton(label: String, color: Color, onClick: () -> Unit) {
    OutlinedButton(
        onClick = onClick,
        shapes = ButtonDefaults.shapes(),
        colors = ButtonDefaults.outlinedButtonColors(contentColor = color),
    ) {
        Text(label)
    }
}

private const val TAG = "CueScreen"
