package app.cue.screen.ui

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import app.cue.screen.R
import app.cue.screen.data.Account
import app.cue.screen.data.SettingsStore
import app.cue.screen.screencore.AccountFields
import app.cue.screen.screencore.ConnectRequest
import app.cue.screen.screencore.ConnectRequest.Problem
import app.cue.screen.screencore.FavoriteAccount
import app.cue.screen.screencore.FavoriteMac
import app.cue.screen.screencore.Favorites
import app.cue.screen.screencore.FavoritesChange
import app.cue.screen.screencore.Refusal
import java.util.UUID

// Adds an account to a Mac, or edits one. Its password stays saved while saving it stays on, and
// follows a new user name; turned off, or with the account removed, the saved password goes.
@Composable
fun AccountEditor(mac: FavoriteMac?, accountId: String?, settings: SettingsStore, onDone: () -> Unit) {
    val original = accountId?.let { id -> mac?.accounts?.firstOrNull { it.id == id } }
    if (mac == null || (accountId != null && original == null)) {
        LaunchedEffect(Unit) { onDone() }
    } else {
        AccountForm(mac, original, settings, onDone)
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun AccountForm(mac: FavoriteMac, original: FavoriteAccount?, settings: SettingsStore, onDone: () -> Unit) {
    val save = rememberEditorSave(settings, onDone)
    val user = rememberTextFieldState(original?.user.orEmpty())
    var choices by rememberSaveable(stateSaver = AccountChoicesSaver) {
        mutableStateOf(original?.let { AccountChoices(it.kind, it.quality, it.savePassword) } ?: AccountChoices())
    }
    var problem by remember { mutableStateOf<Problem?>(null) }
    var userTaken by remember { mutableStateOf(false) }
    var removing by rememberSaveable { mutableStateOf(false) }
    val saved by produceState(false, original) {
        value = original != null && settings.hasSavedPassword(Account(mac.host, mac.port, original.user))
    }
    fun save() {
        if (save.saving) return
        val checked = ConnectRequest.check(mac.host, mac.port, user.text.toString(), choices.kind, 0)
        problem = (checked as? ConnectRequest.Checked.Invalid)?.problem
        userTaken = false
        val request = (checked as? ConnectRequest.Checked.Valid)?.request ?: return
        val fields = AccountFields(request.user, choices.kind, choices.quality, choices.savePassword)
        save.change(accountChange(mac.id, original, fields)) { userTaken = it == Refusal.USER_TAKEN }
    }
    Scaffold(
        topBar = {
            val title = if (original == null) R.string.account_add_title else R.string.account_edit_title
            BackTopBar(title = stringResource(title), onBack = onDone)
        },
    ) { padding ->
        EditorColumn(modifier = Modifier.padding(padding)) {
            Note(stringResource(R.string.account_of, mac.title))
            AccountFieldsBlock(
                user = user,
                userProblem = problem?.message ?: R.string.account_user_taken.takeIf { userTaken },
                choices = choices,
                onChoices = { choices = it },
                savedNote = saved && choices.savePassword,
            )
            Button(
                onClick = ::save,
                enabled = !save.saving,
                shapes = ButtonDefaults.shapes(),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(stringResource(if (original == null) R.string.account_add else R.string.save))
            }
            if (original != null) RemoveButton(stringResource(R.string.account_remove), onClick = { removing = true })
        }
    }
    if (removing && original != null) {
        ConfirmDialog(
            title = stringResource(R.string.account_remove_title, original.user),
            text = stringResource(R.string.account_remove_message),
            confirm = stringResource(R.string.remove),
            onConfirm = {
                removing = false
                save.change({ Favorites.removeAccount(it, original.id) })
            },
            onDismiss = { removing = false },
        )
    }
}

private fun accountChange(
    macId: String,
    original: FavoriteAccount?,
    fields: AccountFields,
): (List<FavoriteMac>) -> FavoritesChange = { macs ->
    if (original != null) {
        Favorites.editAccount(macs, original.id, fields)
    } else {
        val id = UUID.randomUUID().toString()
        val account = FavoriteAccount(id, fields.user, fields.kind, fields.quality, fields.savePassword)
        Favorites.addAccount(macs, macId, account)
    }
}
