package app.cue.screen.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.cue.screen.R
import app.cue.screen.data.Account
import app.cue.screen.data.Form
import app.cue.screen.data.SettingsStore
import app.cue.screen.designsystem.Spacing
import app.cue.screen.screencore.AccountFields
import app.cue.screen.screencore.ConnectRequest
import app.cue.screen.screencore.ConnectRequest.Problem
import app.cue.screen.screencore.KnownKeys
import app.cue.screen.screencore.LocalHosts
import app.cue.screen.screencore.QualityChoice
import app.cue.screen.screencore.SessionKind
import app.cue.screen.session.SessionController
import app.cue.screen.session.SessionPhase
import app.cue.screen.session.Favorite
import app.cue.screen.session.Target
import app.cue.screen.system.LOCAL_NETWORK_PERMISSION
import app.cue.screen.system.localNetworkGranted
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

// A Mac connected to once, by its name or address, which the user may add to the list.
@Composable
fun ConnectScreen(settings: SettingsStore, sessions: SessionController, phase: SessionPhase, onBack: () -> Unit) {
    val form by produceState<Form?>(null, settings) { value = settings.form() }
    Scaffold(
        topBar = { BackTopBar(title = stringResource(R.string.connect_title), onBack = onBack) },
    ) { padding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .imePadding(),
            contentAlignment = Alignment.TopCenter,
        ) {
            form?.let { ConnectForm(initial = it, settings = settings, sessions = sessions, phase = phase) }
        }
    }
}

// The choices beside the fields, which survive the activity's recreation.
private data class Choices(
    val kind: SessionKind,
    val quality: QualityChoice,
    val savePassword: Boolean,
    val addToMacs: Boolean = false,
)

private val ChoicesSaver = listSaver<Choices, Any>(
    save = { listOf(it.kind.name, it.quality.name, it.savePassword, it.addToMacs) },
    restore = {
        Choices(
            SessionKind.valueOf(it[0] as String),
            QualityChoice.valueOf(it[1] as String),
            it[2] as Boolean,
            it[3] as Boolean,
        )
    },
)

// The Mac waiting for the answer to the local network permission, which may come to a recreated
// activity; one added to the list keeps only its account's id there, and is read again.
private val PendingSaver = listSaver<MutableState<Target?>, Any>(
    save = { state ->
        state.value?.run {
            val accountId = favorite?.accountId.orEmpty()
            listOf(request.host, request.port, request.user, kind.name, quality.name, savePassword, accountId)
        }.orEmpty()
    },
    restore = { saved ->
        val field = saved.iterator()
        val target = if (!field.hasNext()) {
            null
        } else {
            Target(
                ConnectRequest(field.next() as String, field.next() as Int, field.next() as String),
                SessionKind.valueOf(field.next() as String),
                QualityChoice.valueOf(field.next() as String),
                field.next() as Boolean,
                (field.next() as String).takeIf { it.isNotEmpty() }?.let { Favorite(macId = "", accountId = it) },
            )
        }
        mutableStateOf(target)
    },
)

private class FormState(
    val host: TextFieldState,
    val port: TextFieldState,
    val user: TextFieldState,
    // Never saveable: the activity's saved state would keep the password for the system.
    val password: TextFieldState,
    choices: MutableState<Choices>,
) {
    var choices by choices
    var problem by mutableStateOf<Problem?>(null)

    fun check(passwordBytes: Int): ConnectRequest.Checked = ConnectRequest.check(
        host.text.toString(),
        port.text.toString(),
        user.text.toString(),
        choices.kind,
        passwordBytes,
    )

    fun form(request: ConnectRequest) = Form(
        host = host.text.toString().trim(),
        port = port.text.toString().trim(),
        user = request.user,
        kind = choices.kind,
        quality = choices.quality,
        savePassword = choices.savePassword,
    )

    // The account the fields name, whose password may be saved.
    val account: Account?
        get() = (check(0) as? ConnectRequest.Checked.Valid)?.request
            ?.let { Account(KnownKeys.normalizedHost(it.host), it.port, it.user) }
}

@Composable
private fun rememberFormState(initial: Form): FormState {
    val host = rememberTextFieldState(initial.host)
    val port = rememberTextFieldState(initial.port)
    val user = rememberTextFieldState(initial.user)
    val password = remember { TextFieldState() }
    val choices = rememberSaveable(stateSaver = ChoicesSaver) {
        mutableStateOf(Choices(initial.kind, initial.quality, initial.savePassword))
    }
    return remember { FormState(host, port, user, password, choices) }
}

@Composable
private fun ConnectForm(initial: Form, settings: SettingsStore, sessions: SessionController, phase: SessionPhase) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val state = rememberFormState(initial)
    var pending by rememberSaveable(saver = PendingSaver) { mutableStateOf<Target?>(null) }
    val savedAccounts by settings.savedAccounts.collectAsStateWithLifecycle(emptyList())

    fun start(target: Target) {
        val password = state.password.text
        val bytes = if (password.isEmpty()) null else utf8(password)
        state.password.clearText()
        sessions.connect(target, bytes)
    }

    // A denial blocks nothing: a Mac that only seems to be on the local network is still tried.
    // A recreated activity has lost the password typed, which is never saved with its state: the
    // Mac is tried then only with a saved one, and otherwise the form waits for it again.
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        val target = pending ?: return@rememberLauncherForActivityResult
        pending = null
        val account = state.account
        scope.launch {
            if (state.password.text.isNotEmpty() || account in settings.savedAccounts.first()) {
                start(current(settings, target))
            }
        }
    }

    fun proceed(target: Target) {
        if (target.needsLocalNetwork() && !localNetworkGranted(context)) {
            pending = target
            permission.launch(LOCAL_NETWORK_PERMISSION)
        } else {
            start(target)
        }
    }

    fun connect() {
        val checked = state.check(utf8Length(state.password.text))
        state.problem = (checked as? ConnectRequest.Checked.Invalid)?.problem
        val request = (checked as? ConnectRequest.Checked.Valid)?.request ?: return
        val choices = state.choices
        scope.launch {
            settings.saveForm(state.form(request))
            proceed(formTarget(settings, request, choices))
        }
    }

    Column(
        modifier = Modifier
            .widthIn(max = Spacing.formWidth)
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = Spacing.screen, vertical = Spacing.item),
        verticalArrangement = Arrangement.spacedBy(Spacing.item),
    ) {
        (phase as? SessionPhase.Ended)?.let { EndNotice(ended = it, sessions = sessions) }
        FormFields(state = state, hasSaved = state.account in savedAccounts, onDone = ::connect)
        Options(state)
        ConnectButton(enabled = phase !is SessionPhase.Active && phase !is SessionPhase.Away, onClick = ::connect)
    }
}

// Added to the list, the Mac's session remembers its display there; a Mac with that account
// already there is not added twice.
private suspend fun formTarget(settings: SettingsStore, request: ConnectRequest, choices: Choices): Target {
    val target = Target(request, choices.kind, choices.quality, choices.savePassword)
    if (!choices.addToMacs) return target
    val fields = AccountFields(request.user, choices.kind, choices.quality, choices.savePassword)
    val added = settings.includeFavorite(request.host, request.port, fields)
    return added?.let { (mac, account) -> Target.of(mac, account) } ?: target
}

// As for a favourite in the list: where the Mac is plainly on the local network, or is to be woken
// there.
private fun Target.needsLocalNetwork(): Boolean =
    LocalHosts.looksLocal(request.host) || (favorite?.hardwareAddress != null && favorite.wakeNetwork != null)

// A Mac added to the list, as the list holds it now.
private suspend fun current(settings: SettingsStore, target: Target): Target =
    target.favorite?.let { Target.of(settings.favorites.first(), it.accountId) } ?: target

@Composable
private fun FormFields(state: FormState, hasSaved: Boolean, onDone: () -> Unit) {
    val problem = state.problem
    val names = KeyboardOptions(
        capitalization = KeyboardCapitalization.None,
        autoCorrectEnabled = false,
        imeAction = ImeAction.Next,
    )
    OutlinedTextField(
        state = state.host,
        modifier = Modifier.fillMaxWidth(),
        label = { Text(stringResource(R.string.field_host)) },
        supportingText = { Text(stringResource(problem.about(HOST_PROBLEMS) ?: R.string.field_host_note)) },
        isError = problem.about(HOST_PROBLEMS) != null,
        lineLimits = TextFieldLineLimits.SingleLine,
        keyboardOptions = names.copy(keyboardType = KeyboardType.Uri),
    )
    OutlinedTextField(
        state = state.port,
        modifier = Modifier.fillMaxWidth(),
        label = { Text(stringResource(R.string.field_port)) },
        supportingText = { Text(stringResource(problem.about(PORT_PROBLEMS) ?: R.string.field_port_note)) },
        isError = problem.about(PORT_PROBLEMS) != null,
        lineLimits = TextFieldLineLimits.SingleLine,
        keyboardOptions = KeyboardOptions(
            keyboardType = KeyboardType.Number,
            autoCorrectEnabled = false,
            imeAction = ImeAction.Next,
        ),
    )
    OutlinedTextField(
        state = state.user,
        modifier = Modifier.fillMaxWidth(),
        label = { Text(stringResource(R.string.field_user)) },
        supportingText = problem.about(USER_PROBLEMS)?.let { { Text(stringResource(it)) } },
        isError = problem.about(USER_PROBLEMS) != null,
        lineLimits = TextFieldLineLimits.SingleLine,
        keyboardOptions = names,
    )
    val passwordNote = problem.about(PASSWORD_PROBLEMS) ?: R.string.field_password_saved.takeIf { hasSaved }
    PasswordField(
        state = state.password,
        onDone = onDone,
        modifier = Modifier.fillMaxWidth(),
        supportingText = passwordNote?.let { { Text(stringResource(it)) } },
        isError = problem.about(PASSWORD_PROBLEMS) != null,
    )
}

@Composable
private fun Options(state: FormState) {
    val choices = state.choices
    SwitchRow(
        text = stringResource(R.string.save_password),
        note = stringResource(R.string.save_password_note),
        checked = choices.savePassword,
        onChange = { state.choices = choices.copy(savePassword = it) },
    )
    SessionChoices(
        kind = choices.kind,
        quality = choices.quality,
        onKind = { state.choices = choices.copy(kind = it) },
        onQuality = { state.choices = choices.copy(quality = it) },
    )
    SwitchRow(
        text = stringResource(R.string.connect_add_to_macs),
        note = stringResource(R.string.connect_add_to_macs_note),
        checked = choices.addToMacs,
        onChange = { state.choices = choices.copy(addToMacs = it) },
    )
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ConnectButton(enabled: Boolean, onClick: () -> Unit) {
    Button(
        onClick = onClick,
        enabled = enabled,
        shapes = ButtonDefaults.shapes(),
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = Spacing.item),
    ) {
        Text(stringResource(R.string.connect))
    }
}

private val HOST_PROBLEMS = setOf(Problem.NO_HOST, Problem.INVALID_HOST)
private val PORT_PROBLEMS = setOf(Problem.INVALID_PORT)
private val USER_PROBLEMS = setOf(Problem.NO_USER, Problem.USER_TOO_LONG, Problem.USER_TOO_LONG_FOR_OWN_SESSION)
private val PASSWORD_PROBLEMS = setOf(Problem.PASSWORD_TOO_LONG_FOR_OWN_SESSION)

private fun Problem?.about(field: Set<Problem>): Int? = this?.takeIf { it in field }?.message
