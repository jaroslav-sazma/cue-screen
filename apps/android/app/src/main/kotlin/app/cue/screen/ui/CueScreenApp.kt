package app.cue.screen.ui

import androidx.compose.animation.ContentTransform
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation3.runtime.NavBackStack
import androidx.navigation3.runtime.NavKey
import androidx.navigation3.runtime.entryProvider
import androidx.navigation3.runtime.rememberNavBackStack
import androidx.navigation3.ui.NavDisplay
import app.cue.screen.data.SettingsStore
import app.cue.screen.screencore.FavoriteMac
import app.cue.screen.session.SessionController
import app.cue.screen.session.SessionPhase
import app.cue.screen.system.MacDiscovery
import kotlinx.serialization.Serializable

@Serializable
data object MacsKey : NavKey

@Serializable
data object ConnectKey : NavKey

// A Mac to edit, or none to add one.
@Serializable
data class MacEditorKey(val macId: String? = null) : NavKey

// An account of a Mac to edit, or none to add one.
@Serializable
data class AccountEditorKey(val macId: String, val accountId: String? = null) : NavKey

@Serializable
data object AboutKey : NavKey

@Serializable
data object LicensesKey : NavKey

@Serializable
data class LicenseKey(val name: String) : NavKey

@Serializable
data object SessionKey : NavKey

// NavDisplay's own cross-fade takes 700 ms; the predictive back gesture keeps its own animation.
private const val SCREEN_CHANGE_MILLIS = 250

private fun screenChange() = ContentTransform(
    fadeIn(tween(SCREEN_CHANGE_MILLIS)),
    fadeOut(tween(SCREEN_CHANGE_MILLIS)),
)

// The list of Macs first; the session screen is shown while a session is on, or away while the app
// is in the background, and only then: the session's phase drives that part of the back stack.
// Going back from the session disconnects it or asks first (SessionScreen); should the back stack
// take it anyway, the session disconnects.
@Composable
fun CueScreenApp(settings: SettingsStore, sessions: SessionController, discovery: MacDiscovery) {
    val phase by sessions.phase.collectAsStateWithLifecycle()
    val favorites by settings.favorites.collectAsStateWithLifecycle(initialValue = null)
    val backStack = rememberNavBackStack(MacsKey)
    val active = phase is SessionPhase.Active || phase is SessionPhase.Away
    LaunchedEffect(active) {
        if (active && backStack.lastOrNull() != SessionKey) backStack.add(SessionKey)
        if (!active) backStack.removeAll { it == SessionKey }
    }
    val back: () -> Unit = { backStack.pop() }
    NavDisplay(
        backStack = backStack,
        onBack = { if (backStack.lastOrNull() == SessionKey) sessions.disconnect() else backStack.pop() },
        transitionSpec = { screenChange() },
        popTransitionSpec = { screenChange() },
        entryProvider = entryProvider {
            entry<MacsKey> {
                MacsScreen(
                    favorites = favorites,
                    settings = settings,
                    sessions = sessions,
                    phase = phase,
                    onNavigate = { backStack.add(it) },
                )
            }
            entry<ConnectKey> { ConnectScreen(settings = settings, sessions = sessions, phase = phase, onBack = back) }
            entry<MacEditorKey> { key ->
                Loaded(favorites) { macs ->
                    MacEditor(
                        original = key.macId?.let { id -> macs.firstOrNull { it.id == id } },
                        editing = key.macId != null,
                        settings = settings,
                        discovery = discovery,
                        onDone = back,
                    )
                }
            }
            entry<AccountEditorKey> { key ->
                Loaded(favorites) { macs ->
                    AccountEditor(
                        mac = macs.firstOrNull { it.id == key.macId },
                        accountId = key.accountId,
                        settings = settings,
                        onDone = back,
                    )
                }
            }
            entry<AboutKey> { AboutScreen(onLicenses = { backStack.add(LicensesKey) }, onBack = back) }
            entry<LicensesKey> { LicensesScreen(onOpen = { backStack.add(LicenseKey(it.name)) }, onBack = back) }
            entry<LicenseKey> { key -> LicenseTextScreen(name = key.name, onBack = back) }
            entry<SessionKey> {
                if (active) SessionScreen(phase = phase, sessions = sessions)
            }
        },
    )
}

// The start screen stays at the bottom.
private fun NavBackStack<NavKey>.pop() {
    if (size > 1) removeAt(lastIndex)
}

// An editor opens with what the settings hold, once they are read.
@Composable
private fun Loaded(favorites: List<FavoriteMac>?, content: @Composable (List<FavoriteMac>) -> Unit) {
    favorites?.let { content(it) }
}
