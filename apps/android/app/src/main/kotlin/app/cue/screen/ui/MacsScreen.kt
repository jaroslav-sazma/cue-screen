package app.cue.screen.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.DropdownMenuPopup
import androidx.compose.material3.DropdownMenuGroup
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MenuDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SegmentedListItem
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.cue.screen.data.Account
import androidx.navigation3.runtime.NavKey
import app.cue.screen.R
import app.cue.screen.data.SettingsStore
import app.cue.screen.designsystem.Spacing
import app.cue.screen.screencore.FavoriteAccount
import app.cue.screen.screencore.FavoriteMac
import app.cue.screen.screencore.Favorites
import app.cue.screen.screencore.LocalHosts
import app.cue.screen.screencore.QualityChoice
import app.cue.screen.screencore.SessionKind
import app.cue.screen.session.SessionController
import app.cue.screen.session.SessionPhase
import app.cue.screen.session.Target
import app.cue.screen.system.LOCAL_NETWORK_PERMISSION
import app.cue.screen.system.localNetworkGranted
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

// The start screen: the Macs the user added, each with its accounts, which connect with a tap; a
// password that is not saved is asked for then. The overflow menu leads to a Mac connected to once
// and to the app's information.
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MacsScreen(
    favorites: List<FavoriteMac>?,
    settings: SettingsStore,
    sessions: SessionController,
    phase: SessionPhase,
    onNavigate: (NavKey) -> Unit,
) {
    val connect = rememberFavoriteConnect(favorites.orEmpty(), settings, sessions)
    val busy = phase is SessionPhase.Active || phase is SessionPhase.Away
    val saved by settings.savedAccounts.collectAsStateWithLifecycle(emptyList())
    Scaffold(
        containerColor = MaterialTheme.colorScheme.surfaceContainer,
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.macs_title)) },
                actions = { MacsMenu(onNavigate) },
                colors = listBarColors(),
            )
        },
        floatingActionButton = {
            if (!favorites.isNullOrEmpty()) {
                ExtendedFloatingActionButton(
                    onClick = { onNavigate(MacEditorKey()) },
                    icon = { Icon(painterResource(R.drawable.ic_add), contentDescription = null) },
                    text = { Text(stringResource(R.string.macs_add)) },
                )
            }
        },
    ) { padding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
            contentAlignment = Alignment.TopCenter,
        ) {
            LazyColumn(
                modifier = Modifier
                    .widthIn(max = Spacing.formWidth)
                    .fillMaxWidth(),
                contentPadding = PaddingValues(
                    start = Spacing.screen,
                    end = Spacing.screen,
                    top = Spacing.item,
                    bottom = Spacing.listEnd,
                ),
                verticalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap),
            ) {
                (phase as? SessionPhase.Ended)?.let { ended ->
                    item(key = "notice") { EndNotice(ended = ended, sessions = sessions) }
                }
                when {
                    favorites == null -> Unit
                    favorites.isEmpty() -> item(key = "empty") { NoMacs(onNavigate) }
                    else -> favorites.forEach { mac ->
                        macSection(mac, saved.toSet(), enabled = !busy, connect = connect, onNavigate = onNavigate)
                    }
                }
            }
        }
    }
    FavoritePrompt(connect, favorites.orEmpty(), sessions)
}

@Composable
private fun MacsMenu(onNavigate: (NavKey) -> Unit) {
    var expanded by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { expanded = true }) {
            Icon(painterResource(R.drawable.ic_more_vert), contentDescription = stringResource(R.string.more_options))
        }
        DropdownMenuPopup(expanded = expanded, onDismissRequest = { expanded = false }) {
            DropdownMenuGroup(shapes = MenuDefaults.groupShape(0, 1)) {
                val items = listOf(
                    R.string.macs_connect_other to ConnectKey,
                    R.string.about_title to AboutKey,
                    R.string.licenses_title to LicensesKey,
                )
                items.forEach { (label, key) ->
                    DropdownMenuItem(
                        text = { Text(stringResource(label)) },
                        onClick = {
                            expanded = false
                            onNavigate(key)
                        },
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun NoMacs(onNavigate: (NavKey) -> Unit) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = Spacing.section),
        verticalArrangement = Arrangement.spacedBy(Spacing.item),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(stringResource(R.string.macs_empty_title), style = MaterialTheme.typography.headlineSmall)
        Text(
            stringResource(R.string.macs_empty_note),
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Button(onClick = { onNavigate(MacEditorKey()) }, shapes = ButtonDefaults.shapes()) {
            Text(stringResource(R.string.macs_add))
        }
        OutlinedButton(onClick = { onNavigate(ConnectKey) }, shapes = ButtonDefaults.shapes()) {
            Text(stringResource(R.string.macs_connect_other))
        }
    }
}

// A Mac's title and address above its accounts, which run as one segmented list with the row that
// adds another.
private fun LazyListScope.macSection(
    mac: FavoriteMac,
    saved: Set<Account>,
    enabled: Boolean,
    connect: FavoriteConnect,
    onNavigate: (NavKey) -> Unit,
) {
    item(key = "mac-${mac.id}") { MacHeader(mac, onEdit = { onNavigate(MacEditorKey(mac.id)) }) }
    val count = mac.accounts.size + 1
    itemsIndexed(mac.accounts, key = { _, account -> "account-${account.id}" }) { index, account ->
        AccountRow(
            mac = mac,
            account = account,
            saved = account.savePassword && Account(mac.endpoint.host, mac.port, account.user) in saved,
            index = index,
            count = count,
            enabled = enabled,
            onConnect = { connect.connect(account.id) },
            onEdit = { onNavigate(AccountEditorKey(mac.id, account.id)) },
        )
    }
    item(key = "add-${mac.id}") {
        AddAccountRow(index = count - 1, count = count, onClick = { onNavigate(AccountEditorKey(mac.id)) })
    }
}

@Composable
private fun MacHeader(mac: FavoriteMac, onEdit: () -> Unit) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = Spacing.section, bottom = Spacing.tight),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Spacing.item),
    ) {
        Icon(
            painterResource(R.drawable.ic_display),
            contentDescription = null,
            tint = MaterialTheme.colorScheme.primary,
        )
        Column(modifier = Modifier.weight(1f)) {
            Text(
                mac.title,
                style = MaterialTheme.typography.titleMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.semantics { heading() },
            )
            Text(
                address(mac.host, mac.port),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        IconButton(onClick = onEdit) {
            Icon(
                painterResource(R.drawable.ic_edit),
                contentDescription = stringResource(R.string.mac_edit_named, mac.title),
            )
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun AccountRow(
    mac: FavoriteMac,
    account: FavoriteAccount,
    saved: Boolean,
    index: Int,
    count: Int,
    enabled: Boolean,
    onConnect: () -> Unit,
    onEdit: () -> Unit,
) {
    // TalkBack says what a tap does: "Double-tap to connect as alice to Studio".
    val connectLabel = stringResource(R.string.connect_as, account.user, mac.title)
    val described = if (enabled) {
        Modifier.semantics {
            onClick(label = connectLabel) {
                onConnect()
                true
            }
        }
    } else {
        Modifier
    }
    SegmentedListItem(
        onClick = onConnect,
        shapes = ListItemDefaults.segmentedShapes(index, count),
        enabled = enabled,
        modifier = described,
        leadingContent = { Icon(painterResource(R.drawable.ic_person), contentDescription = null) },
        supportingContent = { Text(accountSummary(account, saved)) },
        trailingContent = {
            IconButton(onClick = onEdit) {
                Icon(
                    painterResource(R.drawable.ic_edit),
                    contentDescription = stringResource(R.string.account_edit_named, account.user),
                )
            }
        },
    ) {
        Text(account.user, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun AddAccountRow(index: Int, count: Int, onClick: () -> Unit) {
    SegmentedListItem(
        onClick = onClick,
        shapes = ListItemDefaults.segmentedShapes(index, count),
        leadingContent = { Icon(painterResource(R.drawable.ic_add), contentDescription = null) },
    ) {
        Text(stringResource(R.string.account_add))
    }
}

@Composable
private fun accountSummary(account: FavoriteAccount, saved: Boolean): String {
    val parts = listOfNotNull(
        stringResource(if (account.kind == SessionKind.OWN) R.string.session_own else R.string.session_console),
        stringResource(
            if (account.quality == QualityChoice.ADAPTIVE) R.string.quality_adaptive else R.string.quality_full,
        ),
        stringResource(R.string.account_password_saved).takeIf { saved },
    )
    return parts.joinToString(stringResource(R.string.list_separator))
}

// Connecting to a favourite: the local network permission first where the Mac is plainly on the
// local network or is to be woken there, then the saved password, or the password typed into a
// prompt. What waits survives the activity's recreation as the account's id, never the password.
private class FavoriteConnect(val connect: (String) -> Unit, val prompting: Target?, val dismiss: () -> Unit)

@Composable
private fun rememberFavoriteConnect(
    favorites: List<FavoriteMac>,
    settings: SettingsStore,
    sessions: SessionController,
): FavoriteConnect {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var pending by rememberSaveable { mutableStateOf<String?>(null) }
    var prompting by rememberSaveable { mutableStateOf<String?>(null) }

    fun withPassword(accountId: String) {
        scope.launch {
            val target = Target.of(settings.favorites.first(), accountId) ?: return@launch
            if (target.savePassword && settings.hasSavedPassword(target.account)) {
                sessions.connect(target, null)
            } else {
                prompting = accountId
            }
        }
    }

    // A denial blocks nothing: the Mac is still tried.
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        pending?.let(::withPassword)
        pending = null
    }

    fun connect(accountId: String) {
        val mac = Favorites.macOfAccount(favorites, accountId) ?: return
        val wakes = mac.macAddress != null && mac.network != null
        if ((LocalHosts.looksLocal(mac.host) || wakes) && !localNetworkGranted(context)) {
            pending = accountId
            permission.launch(LOCAL_NETWORK_PERMISSION)
        } else {
            withPassword(accountId)
        }
    }

    return FavoriteConnect(::connect, prompting?.let { Target.of(favorites, it) }, dismiss = { prompting = null })
}

@Composable
private fun FavoritePrompt(connect: FavoriteConnect, favorites: List<FavoriteMac>, sessions: SessionController) {
    val target = connect.prompting ?: return
    val mac = Favorites.mac(favorites, target.favorite?.macId.orEmpty()) ?: return
    ConnectPrompt(
        user = target.request.user,
        mac = mac.title,
        saves = target.savePassword,
        ownSession = target.kind == SessionKind.OWN,
        onConnect = { password ->
            connect.dismiss()
            sessions.connect(target, password)
        },
        onCancel = connect.dismiss,
    )
}
