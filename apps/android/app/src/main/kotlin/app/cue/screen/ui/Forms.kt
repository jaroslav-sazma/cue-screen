package app.cue.screen.ui

import android.util.Log
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import app.cue.screen.R
import app.cue.screen.data.SettingsStore
import app.cue.screen.designsystem.Spacing
import app.cue.screen.screencore.FavoriteMac
import app.cue.screen.screencore.FavoritesChange
import app.cue.screen.screencore.QualityChoice
import app.cue.screen.screencore.Refusal
import app.cue.screen.screencore.SessionKind
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import java.io.IOException

@Composable
fun SwitchRow(text: String, note: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .toggleable(value = checked, role = Role.Switch, onValueChange = onChange)
            .padding(vertical = Spacing.tight),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Spacing.item),
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(text, style = MaterialTheme.typography.bodyLarge)
            Text(note, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Switch(checked = checked, onCheckedChange = null)
    }
}

@Composable
fun <T> Choice(
    title: String,
    options: List<T>,
    selected: T,
    label: @Composable (T) -> String,
    note: String,
    onSelect: (T) -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(Spacing.tight)) {
        Text(title, style = MaterialTheme.typography.titleSmall)
        ConnectedChoice(options = options, selected = selected, label = label, onSelect = onSelect)
        Text(note, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

// The session's kind and quality, as the connect form and the account editor offer them.
@Composable
fun SessionChoices(
    kind: SessionKind,
    quality: QualityChoice,
    onKind: (SessionKind) -> Unit,
    onQuality: (QualityChoice) -> Unit,
) {
    Choice(
        title = stringResource(R.string.session_title),
        options = SessionKind.entries,
        selected = kind,
        label = { stringResource(if (it == SessionKind.OWN) R.string.session_own else R.string.session_console) },
        note = stringResource(
            if (kind == SessionKind.OWN) R.string.session_own_note else R.string.session_console_note,
        ),
        onSelect = onKind,
    )
    Choice(
        title = stringResource(R.string.quality_title),
        options = QualityChoice.entries,
        selected = quality,
        label = {
            stringResource(if (it == QualityChoice.ADAPTIVE) R.string.quality_adaptive else R.string.quality_full)
        },
        note = stringResource(
            when (quality) {
                QualityChoice.ADAPTIVE -> R.string.quality_adaptive_note
                QualityChoice.FULL -> R.string.quality_full_note
            },
        ),
        onSelect = onQuality,
    )
}

// The account's choices, which survive the activity's recreation.
internal data class AccountChoices(
    val kind: SessionKind = SessionKind.OWN,
    val quality: QualityChoice = QualityChoice.ADAPTIVE,
    val savePassword: Boolean = false,
)

internal val AccountChoicesSaver = listSaver<AccountChoices, Any>(
    save = { listOf(it.kind.name, it.quality.name, it.savePassword) },
    restore = {
        AccountChoices(SessionKind.valueOf(it[0] as String), QualityChoice.valueOf(it[1] as String), it[2] as Boolean)
    },
)

// The user name and the choices of an account, for a Mac's first account and for the account editor.
@Composable
internal fun AccountFieldsBlock(
    user: TextFieldState,
    @StringRes userProblem: Int?,
    choices: AccountChoices,
    onChoices: (AccountChoices) -> Unit,
    savedNote: Boolean = false,
) {
    OutlinedTextField(
        state = user,
        modifier = Modifier.fillMaxWidth(),
        label = { Text(stringResource(R.string.field_user)) },
        supportingText = userProblem?.let { { Text(stringResource(it)) } },
        isError = userProblem != null,
        lineLimits = TextFieldLineLimits.SingleLine,
        keyboardOptions = NAMES,
    )
    SessionChoices(
        kind = choices.kind,
        quality = choices.quality,
        onKind = { onChoices(choices.copy(kind = it)) },
        onQuality = { onChoices(choices.copy(quality = it)) },
    )
    val note = if (savedNote) R.string.account_save_password_saved else R.string.account_save_password_note
    SwitchRow(
        text = stringResource(R.string.save_password),
        note = stringResource(note),
        checked = choices.savePassword,
        onChange = { onChoices(choices.copy(savePassword = it)) },
    )
}

// The column of an editor's fields, scrolling above the keyboard.
@Composable
internal fun EditorColumn(modifier: Modifier, content: @Composable () -> Unit) {
    Box(
        modifier = modifier
            .fillMaxSize()
            .imePadding(),
        contentAlignment = Alignment.TopCenter,
    ) {
        Column(
            modifier = Modifier
                .widthIn(max = Spacing.formWidth)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = Spacing.screen, vertical = Spacing.item),
            verticalArrangement = Arrangement.spacedBy(Spacing.item),
        ) {
            content()
        }
    }
}

@Composable
internal fun SectionTitle(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.titleSmall,
        color = MaterialTheme.colorScheme.primary,
        modifier = Modifier
            .padding(top = Spacing.item)
            .semantics { heading() },
    )
}

@Composable
internal fun Note(text: String, error: Boolean = false) {
    Text(
        text,
        style = MaterialTheme.typography.bodySmall,
        color = if (error) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun RemoveButton(label: String, onClick: () -> Unit) {
    OutlinedButton(
        onClick = onClick,
        shapes = ButtonDefaults.shapes(),
        colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Text(label)
    }
}

internal val NAMES = KeyboardOptions(
    capitalization = KeyboardCapitalization.None,
    autoCorrectEnabled = false,
    imeAction = ImeAction.Next,
)

// An editor's change of the favourites, one at a time: a second tap while one is being saved does
// nothing, and a refused change leaves the editor open to say why.
internal class EditorSave(
    private val scope: CoroutineScope,
    private val settings: SettingsStore,
    private val onDone: State<() -> Unit>,
) {
    var saving by mutableStateOf(false)
        private set

    fun change(change: (List<FavoriteMac>) -> FavoritesChange, onRefused: (Refusal) -> Unit = {}) {
        if (saving) return
        saving = true
        scope.launch {
            // A failed write leaves the editor open with what was typed, to try again.
            val refused = try {
                settings.changeFavorites(change)
            } catch (error: IOException) {
                Log.w(TAG, "The favourites could not be saved", error)
                saving = false
                return@launch
            }
            saving = false
            if (refused == null) onDone.value() else onRefused(refused)
        }
    }
}

@Composable
internal fun rememberEditorSave(settings: SettingsStore, onDone: () -> Unit): EditorSave {
    val scope = rememberCoroutineScope()
    val done = rememberUpdatedState(onDone)
    return remember(settings) { EditorSave(scope, settings, done) }
}

private const val TAG = "CueScreen"
