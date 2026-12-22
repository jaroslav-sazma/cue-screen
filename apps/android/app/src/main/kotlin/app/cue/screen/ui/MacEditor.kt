package app.cue.screen.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import app.cue.screen.R
import app.cue.screen.data.SettingsStore
import app.cue.screen.designsystem.Spacing
import app.cue.screen.screencore.ConnectRequest
import app.cue.screen.screencore.ConnectRequest.Problem
import app.cue.screen.screencore.Discovery
import app.cue.screen.screencore.FavoriteAccount
import app.cue.screen.screencore.FavoriteMac
import app.cue.screen.screencore.Favorites
import app.cue.screen.screencore.FavoritesChange
import app.cue.screen.screencore.MacAddress
import app.cue.screen.screencore.MacFields
import app.cue.screen.screencore.Refusal
import app.cue.screen.system.MacDiscovery
import kotlinx.coroutines.launch
import java.util.UUID

// Adds a Mac with its first account, or edits a Mac: its name, its address and how to wake it.
// Adding can take the Mac from the system's picker of the Macs on the local network. Removing a
// Mac removes its accounts' saved passwords and the key pinned to its address.
@Composable
fun MacEditor(
    original: FavoriteMac?,
    editing: Boolean,
    settings: SettingsStore,
    discovery: MacDiscovery,
    onDone: () -> Unit,
) {
    if (editing && original == null) {
        LaunchedEffect(Unit) { onDone() }
        return
    }
    val save = rememberEditorSave(settings, onDone)
    val state = rememberMacFields(original)
    var removing by rememberSaveable { mutableStateOf(false) }
    fun change(change: (List<FavoriteMac>) -> FavoritesChange) {
        save.change(change) { state.addressTaken = it == Refusal.ADDRESS_TAKEN }
    }
    Scaffold(
        topBar = {
            BackTopBar(
                title = stringResource(if (original == null) R.string.mac_add_title else R.string.mac_edit_title),
                onBack = onDone,
            )
        },
    ) { padding ->
        EditorColumn(modifier = Modifier.padding(padding)) {
            if (original == null) FindButton(state, discovery)
            MacSection(state)
            if (original == null) FirstAccountSection(state)
            WakeSection(state)
            Button(
                onClick = { if (!save.saving) state.save(original)?.let(::change) },
                enabled = !save.saving,
                shapes = ButtonDefaults.shapes(),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(stringResource(if (original == null) R.string.mac_add else R.string.save))
            }
            if (original != null) {
                RemoveButton(stringResource(R.string.mac_remove), onClick = { removing = true })
            }
        }
    }
    if (removing && original != null) {
        ConfirmDialog(
            title = stringResource(R.string.mac_remove_title, original.title),
            text = stringResource(R.string.mac_remove_message),
            confirm = stringResource(R.string.remove),
            onConfirm = {
                removing = false
                change { Favorites.removeMac(it, original.id) }
            },
            onDismiss = { removing = false },
        )
    }
}

// The fields survive the activity's recreation; their problems are shown once Save is tapped.
private class MacFieldsState(
    val name: TextFieldState,
    val address: TextFieldState,
    val bonjour: TextFieldState,
    val hardware: TextFieldState,
    val user: TextFieldState,
    choices: MutableState<AccountChoices>,
) {
    var choices by choices
    var addressProblem by mutableStateOf<Problem?>(null)
    var addressTaken by mutableStateOf(false)
    var userProblem by mutableStateOf<Problem?>(null)
    var hardwareInvalid by mutableStateOf(false)
    var bonjourInvalid by mutableStateOf(false)
    var searching by mutableStateOf(false)
    var notFound by mutableStateOf(false)

    // The change to make, or null when a field is wrong.
    fun save(original: FavoriteMac?): ((List<FavoriteMac>) -> FavoritesChange)? {
        val checked = ConnectRequest.checkAddress(address.text.toString(), "")
        addressProblem = (checked as? ConnectRequest.AddressCheck.Invalid)?.problem
        addressTaken = false
        val typedHardware = hardware.text.toString().trim()
        val macAddress = MacAddress.parse(typedHardware)
        hardwareInvalid = typedHardware.isNotEmpty() && macAddress == null
        val typedBonjour = bonjour.text.toString().trim()
        bonjourInvalid = typedBonjour.isNotEmpty() && Discovery.bonjourName(typedBonjour) == null
        val valid = checked as? ConnectRequest.AddressCheck.Valid
        val account = if (original == null && valid != null) firstAccount(valid) else null
        val fields = valid?.takeUnless { hardwareInvalid || bonjourInvalid }
            ?.let { MacFields(name.text.toString(), it.host, it.port, typedBonjour.ifEmpty { null }, macAddress) }
        return when {
            fields == null -> null
            original != null -> { macs -> Favorites.editMac(macs, original.id, fields) }
            account == null -> null
            else -> { macs -> Favorites.addMac(macs, UUID.randomUUID().toString(), fields, account) }
        }
    }

    private fun firstAccount(address: ConnectRequest.AddressCheck.Valid): FavoriteAccount? {
        val checked = ConnectRequest.check(address.host, address.port, user.text.toString(), choices.kind, 0)
        userProblem = (checked as? ConnectRequest.Checked.Invalid)?.problem
        val request = (checked as? ConnectRequest.Checked.Valid)?.request ?: return null
        return FavoriteAccount(
            id = UUID.randomUUID().toString(),
            user = request.user,
            kind = choices.kind,
            quality = choices.quality,
            savePassword = choices.savePassword,
        )
    }
}

@Composable
private fun rememberMacFields(original: FavoriteMac?): MacFieldsState {
    val name = rememberTextFieldState(original?.name.orEmpty())
    val address = rememberTextFieldState(original?.let { addressText(it.host, it.port) }.orEmpty())
    val bonjour = rememberTextFieldState(original?.bonjourName.orEmpty())
    val hardware = rememberTextFieldState(original?.hardwareAddress.orEmpty())
    val user = rememberTextFieldState()
    val choices = rememberSaveable(stateSaver = AccountChoicesSaver) { mutableStateOf(AccountChoices()) }
    return remember { MacFieldsState(name, address, bonjour, hardware, user, choices) }
}

// An IPv6 address takes brackets before its port.
private fun addressText(host: String, port: Int): String = when {
    port == ConnectRequest.DEFAULT_PORT -> host
    ':' in host -> "[$host]:$port"
    else -> "$host:$port"
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun FindButton(state: MacFieldsState, discovery: MacDiscovery) {
    val scope = rememberCoroutineScope()
    Column(verticalArrangement = Arrangement.spacedBy(Spacing.tight)) {
        OutlinedButton(
            onClick = {
                state.searching = true
                state.notFound = false
                scope.launch {
                    val result = discovery.pick()
                    state.searching = false
                    when (result) {
                        is MacDiscovery.Result.Found -> state.fill(result)
                        MacDiscovery.Result.Failed -> state.notFound = true
                        MacDiscovery.Result.None -> Unit
                    }
                }
            },
            enabled = !state.searching,
            shapes = ButtonDefaults.shapes(),
            modifier = Modifier.fillMaxWidth(),
        ) {
            if (state.searching) {
                LoadingIndicator(modifier = Modifier.size(ButtonDefaults.IconSize))
            } else {
                Icon(
                    painterResource(R.drawable.ic_search),
                    contentDescription = null,
                    modifier = Modifier.size(ButtonDefaults.IconSize),
                )
            }
            Spacer(Modifier.size(ButtonDefaults.IconSpacing))
            Text(stringResource(R.string.mac_find))
        }
        val note = if (state.notFound) R.string.mac_find_failed else R.string.mac_find_note
        Note(stringResource(note), error = state.notFound)
    }
}

private fun MacFieldsState.fill(found: MacDiscovery.Result.Found) {
    val mac = found.mac
    address.setTextAndPlaceCursorAtEnd(addressText(mac.host, mac.port))
    bonjour.setTextAndPlaceCursorAtEnd(mac.bonjourName.orEmpty())
    if (name.text.isBlank()) name.setTextAndPlaceCursorAtEnd(mac.bonjourName.orEmpty())
}

@Composable
private fun MacSection(state: MacFieldsState) {
    SectionTitle(stringResource(R.string.mac_section))
    OutlinedTextField(
        state = state.name,
        modifier = Modifier.fillMaxWidth(),
        label = { Text(stringResource(R.string.mac_name)) },
        supportingText = { Text(stringResource(R.string.mac_name_note)) },
        lineLimits = TextFieldLineLimits.SingleLine,
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Words, imeAction = ImeAction.Next),
    )
    OutlinedTextField(
        state = state.address,
        modifier = Modifier.fillMaxWidth(),
        label = { Text(stringResource(R.string.field_host)) },
        supportingText = {
            val note = state.addressProblem?.message
                ?: R.string.mac_address_taken.takeIf { state.addressTaken }
                ?: R.string.mac_address_note
            Text(stringResource(note))
        },
        isError = state.addressProblem != null || state.addressTaken,
        lineLimits = TextFieldLineLimits.SingleLine,
        keyboardOptions = NAMES.copy(keyboardType = KeyboardType.Uri),
    )
}

@Composable
private fun FirstAccountSection(state: MacFieldsState) {
    SectionTitle(stringResource(R.string.account_section))
    AccountFieldsBlock(
        user = state.user,
        userProblem = state.userProblem?.message,
        choices = state.choices,
        onChoices = { state.choices = it },
    )
}

@Composable
private fun WakeSection(state: MacFieldsState) {
    SectionTitle(stringResource(R.string.wake_section))
    OutlinedTextField(
        state = state.hardware,
        modifier = Modifier.fillMaxWidth(),
        label = { Text(stringResource(R.string.wake_hardware)) },
        placeholder = { Text(HARDWARE_EXAMPLE) },
        supportingText = {
            val note = if (state.hardwareInvalid) R.string.wake_hardware_invalid else R.string.wake_hardware_note
            Text(stringResource(note))
        },
        isError = state.hardwareInvalid,
        lineLimits = TextFieldLineLimits.SingleLine,
        keyboardOptions = NAMES.copy(keyboardType = KeyboardType.Ascii),
    )
    OutlinedTextField(
        state = state.bonjour,
        modifier = Modifier.fillMaxWidth(),
        label = { Text(stringResource(R.string.wake_bonjour)) },
        supportingText = {
            val note = if (state.bonjourInvalid) R.string.wake_bonjour_invalid else R.string.wake_bonjour_note
            Text(stringResource(note))
        },
        isError = state.bonjourInvalid,
        lineLimits = TextFieldLineLimits.SingleLine,
        keyboardOptions = NAMES.copy(imeAction = ImeAction.Done),
    )
    Note(stringResource(R.string.wake_note))
}

private const val HARDWARE_EXAMPLE = "a4:83:e7:01:02:03"
