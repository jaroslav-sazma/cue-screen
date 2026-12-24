package app.cue.screen.ui

import androidx.activity.compose.LocalActivity
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imeAnimationTarget
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.DropdownMenuGroup
import androidx.compose.material3.DropdownMenuPopup
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MenuAnchorPosition
import androidx.compose.material3.MenuDefaults
import androidx.compose.material3.SelectableDropdownMenuItem
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import app.cue.screen.R
import app.cue.screen.designsystem.Spacing
import app.cue.screen.screencore.DisplayChoice
import app.cue.screen.screencore.InputCommand
import app.cue.screen.screencore.PixelRect
import app.cue.screen.screencore.RemoteDisplay
import app.cue.screen.screencore.RemoteLayout
import app.cue.screen.screencore.SessionKind
import app.cue.screen.session.ConnectionState
import app.cue.screen.session.PictureFeed
import app.cue.screen.session.SessionController
import app.cue.screen.session.SessionPhase

// The session full screen: the Mac's picture edge to edge with the system bars hidden until a
// swipe shows them for a moment, the state of the connection over it until the picture streams,
// and at the bottom left the keyboard's button with the choice of the Mac's display beside it.
// The screen stays on while it shows. A swipe back disconnects, since with the bars hidden a first
// swipe only shows them; any other Back asks first. It also shows a session the app left, which
// connects again when the app comes back, and asks for the password then if none is saved.
@Composable
fun SessionScreen(phase: SessionPhase, sessions: SessionController) {
    Immersive()
    val active = phase as? SessionPhase.Active
    val away = phase as? SessionPhase.Away
    var confirming by rememberSaveable { mutableStateOf(false) }
    var tooLarge by remember(active?.feed) { mutableStateOf<TooLarge?>(null) }
    var unavailable by remember { mutableStateOf(false) }
    SessionBack(onSwipe = sessions::disconnect, onOther = { confirming = true })
    val keyboard = rememberSessionKeyboard(sessions, active?.feed)
    var coverTop by remember { mutableStateOf<Float?>(null) }
    val layout = active?.layout
    val shown = layout?.let(DisplayChoice::shown)
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color.Black),
    ) {
        // Composed while the session is away too, so that its zoom and position await its return.
        SessionPicture(
            feed = active?.feed,
            source = active?.let { DisplayChoice.source(layout, it.framebufferWidth, it.framebufferHeight) }
                ?: PixelRect(0, 0, 0, 0),
            density = shown?.density ?: 1.0,
            coverTop = coverTop,
            onTooLarge = { tooLarge = it },
            onUnavailable = { unavailable = true },
            onInput = { commands ->
                if (commands.any { it is InputCommand.Click }) keyboard.flush()
                sessions.send(keyboard.alongside(commands))
            },
        )
        if (active != null) {
            Session(active, shown, notice(unavailable, tooLarge), sessions, keyboard, onCover = { coverTop = it })
        } else {
            Status(R.string.state_connecting, busy = true)
        }
    }
    active?.keyPrompt?.let { fingerprint ->
        TrustKeyDialog(
            address = address(active.target.request.host, active.target.request.port),
            fingerprint = fingerprint,
            onAnswer = sessions::answerKey,
        )
    }
    if (away?.needsPassword == true) {
        PasswordPrompt(
            user = away.target.request.user,
            host = away.target.request.host,
            onConnect = sessions::reconnect,
            onCancel = sessions::disconnect,
        )
    } else if (confirming && active?.keyPrompt == null) {
        DisconnectDialog(
            onAnswer = { disconnect ->
                confirming = false
                if (disconnect) sessions.disconnect()
            },
        )
    }
}

// Another connection starts with nothing held. The activity stops before the app leaves, which
// disconnects, and before a rotation recreates the screen, so nothing typed stays behind on the
// phone or down on the Mac.
@Composable
private fun rememberSessionKeyboard(sessions: SessionController, feed: PictureFeed?): SessionKeyboard {
    val keyboard = remember { SessionKeyboard(sessions::send) }
    LaunchedEffect(feed) { keyboard.reset() }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { keyboard.putAway() }
    DisposableEffect(keyboard) {
        onDispose { keyboard.putAway() }
    }
    return keyboard
}

// While the keyboard shows, the special keys' bar rides on it and the buttons at the bottom left
// give way to it; when it has gone, nothing the bar switched on stays on.
@Composable
private fun BoxScope.Session(
    active: SessionPhase.Active,
    shown: RemoteDisplay?,
    notice: String?,
    sessions: SessionController,
    keyboard: SessionKeyboard,
    onCover: (Float?) -> Unit,
) {
    val snackbar = remember { SnackbarHostState() }
    val notSaved = stringResource(R.string.session_password_not_saved)
    LaunchedEffect(active.passwordNotSaved) {
        if (active.passwordNotSaved) snackbar.showSnackbar(notSaved)
    }
    val layout = active.layout
    if (active.state != ConnectionState.STREAMING) {
        Status(
            active.state.message(ownSession = active.target.kind == SessionKind.OWN),
            busy = active.state != ConnectionState.NOT_RESPONDING,
        )
    }
    val safe = Modifier
        .windowInsetsPadding(WindowInsets.displayCutout)
        .padding(Spacing.screen)
    notice?.let { Notice(it, modifier = safe.align(Alignment.Center)) }
    val density = LocalDensity.current
    val keyboardShown = WindowInsets.ime.getBottom(density) > 0
    val typing = keyboardShown || WindowInsets.imeAnimationTarget.getBottom(density) > 0
    LaunchedEffect(typing) {
        if (!typing) keyboard.putAway()
    }
    KeyboardField(keyboard, modifier = safe.align(Alignment.BottomStart))
    AnimatedVisibility(
        visible = !typing,
        enter = fadeIn(MaterialTheme.motionScheme.fastEffectsSpec()) +
            scaleIn(MaterialTheme.motionScheme.fastSpatialSpec()),
        exit = fadeOut(MaterialTheme.motionScheme.fastEffectsSpec()) +
            scaleOut(MaterialTheme.motionScheme.fastSpatialSpec()),
        modifier = safe.align(Alignment.BottomStart),
    ) {
        Controls(layout, shown, onKeyboard = keyboard::show, onSelect = sessions::showDisplay)
    }
    if (keyboardShown) {
        SpecialKeys(keyboard, onCover = onCover, modifier = Modifier.align(Alignment.BottomStart))
    }
    SnackbarHost(snackbar, modifier = safe.align(Alignment.BottomCenter))
}

// The bars come back for a moment with a swipe from an edge and hide again by themselves. The
// system takes no snapshot of the session for Recents, which it would keep on disk too, so that
// the Mac's picture shows nowhere once the app has left the screen.
@Composable
private fun Immersive() {
    val view = LocalView.current
    val activity = LocalActivity.current
    DisposableEffect(view, activity) {
        val controller = activity?.window?.let { WindowCompat.getInsetsController(it, view) }
        controller?.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        controller?.hide(WindowInsetsCompat.Type.systemBars())
        view.keepScreenOn = true
        activity?.setRecentsScreenshotEnabled(false)
        onDispose {
            activity?.setRecentsScreenshotEnabled(true)
            controller?.show(WindowInsetsCompat.Type.systemBars())
            view.keepScreenOn = false
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Status(message: Int, busy: Boolean) {
    Box(
        modifier = Modifier
            .fillMaxSize()
            .windowInsetsPadding(WindowInsets.displayCutout)
            .padding(Spacing.screen),
        contentAlignment = Alignment.Center,
    ) {
        Card(modifier = Modifier.widthIn(max = Spacing.formWidth)) {
            Row(
                modifier = Modifier.padding(Spacing.screen),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Spacing.item),
            ) {
                if (busy) LoadingIndicator()
                Text(stringResource(message), style = MaterialTheme.typography.titleMedium)
            }
        }
    }
}

// Why the picture does not show, if the renderer says so.
@Composable
private fun notice(unavailable: Boolean, tooLarge: TooLarge?): String? = when {
    unavailable -> stringResource(R.string.session_no_renderer)
    tooLarge != null -> stringResource(R.string.session_too_large, tooLarge.width, tooLarge.height, tooLarge.limit)
    else -> null
}

@Composable
private fun Notice(text: String, modifier: Modifier) {
    Card(modifier = modifier.widthIn(max = Spacing.formWidth)) {
        Text(text, modifier = Modifier.padding(Spacing.screen), style = MaterialTheme.typography.bodyMedium)
    }
}

// Once the Mac has laid out its displays, the keyboard's button, and beside it the choice of the
// display when the Mac has more than one.
@Composable
private fun Controls(layout: RemoteLayout?, shown: RemoteDisplay?, onKeyboard: () -> Unit, onSelect: (Int) -> Unit) {
    val options = layout?.let(DisplayChoice::options).orEmpty()
    Row(
        horizontalArrangement = Arrangement.spacedBy(Spacing.item),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (layout != null) KeyboardButton(onClick = onKeyboard)
        if (options.isNotEmpty()) DisplaySelector(options, shown, onSelect)
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun DisplaySelector(options: List<RemoteDisplay>, shown: RemoteDisplay?, onSelect: (Int) -> Unit) {
    var expanded by remember { mutableStateOf(false) }
    Box {
        FilledTonalButton(onClick = { expanded = true }, shapes = ButtonDefaults.shapes()) {
            Icon(
                painterResource(R.drawable.ic_display),
                contentDescription = null,
                modifier = Modifier.size(ButtonDefaults.IconSize),
            )
            Spacer(Modifier.size(ButtonDefaults.IconSpacing))
            Text(shown?.let { displayName(it, options) } ?: stringResource(R.string.session_display_choose))
        }
        DropdownMenuPopup(
            expanded = expanded,
            onDismissRequest = { expanded = false },
            popupPositionProvider = MenuDefaults.rememberDropdownMenuPopupPositionProvider(MenuAnchorPosition.Above),
        ) {
            DropdownMenuGroup(shapes = MenuDefaults.groupShape(0, 1)) {
                options.forEachIndexed { index, display ->
                    SelectableDropdownMenuItem(
                        selected = display.id == shown?.id,
                        onClick = {
                            expanded = false
                            if (display.id != shown?.id) onSelect(display.id)
                        },
                        text = { Text(displayName(display, options)) },
                        supportingText = {
                            val points = display.points
                            Text(stringResource(R.string.session_display_points, points.width, points.height))
                        },
                        shapes = MenuDefaults.itemShape(index, options.size),
                    )
                }
            }
        }
    }
}

@Composable
private fun displayName(display: RemoteDisplay, options: List<RemoteDisplay>): String = if (display.isMain) {
    stringResource(R.string.session_display_main)
} else {
    stringResource(R.string.session_display_other, options.indexOf(display) + 1)
}
