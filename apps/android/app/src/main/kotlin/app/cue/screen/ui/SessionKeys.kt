package app.cue.screen.ui

import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.viewinterop.AndroidView
import app.cue.screen.R
import app.cue.screen.designsystem.Spacing
import app.cue.screen.screencore.Keysym
import app.cue.screen.screencore.Latch
import app.cue.screen.screencore.ModifierKey

@Composable
internal fun KeyboardButton(onClick: () -> Unit) {
    FilledTonalIconButton(
        onClick = onClick,
        shapes = IconButtonDefaults.shapes(),
        modifier = Modifier.size(Spacing.control),
    ) {
        Icon(painterResource(R.drawable.ic_keyboard), contentDescription = stringResource(R.string.keyboard_show))
    }
}

// The view the keyboard types into, the size of the keyboard's button and under it.
@Composable
internal fun KeyboardField(keyboard: SessionKeyboard, modifier: Modifier = Modifier) {
    AndroidView(
        factory = { context -> RemoteKeyboardView(context, keyboard).also { keyboard.view = it } },
        onRelease = { if (keyboard.view === it) keyboard.view = null },
        modifier = modifier.size(Spacing.control),
    )
}

// Right above the keyboard, the keys a phone's keyboard lacks, and over them the text the keyboard
// is composing. `onCover` gets the top of the bar in the window's pixels, which the picture may be
// lifted to, and null once the bar is gone.
@Composable
internal fun SpecialKeys(keyboard: SessionKeyboard, onCover: (Float?) -> Unit, modifier: Modifier = Modifier) {
    val cover by rememberUpdatedState(onCover)
    DisposableEffect(Unit) {
        onDispose { cover(null) }
    }
    Column(modifier = modifier.windowInsetsPadding(WindowInsets.ime)) {
        val composing = keyboard.composing
        if (composing.isNotEmpty()) Composing(composing)
        Surface(
            color = MaterialTheme.colorScheme.surfaceContainer,
            modifier = Modifier
                .fillMaxWidth()
                .onGloballyPositioned { cover(it.positionInWindow().y) },
        ) {
            Row(
                modifier = Modifier
                    .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))
                    .padding(Spacing.tight),
                horizontalArrangement = Arrangement.spacedBy(Spacing.tight),
            ) {
                for (modifierKey in BAR_MODIFIERS) {
                    ModifierCap(modifierKey, keyboard.latches[modifierKey] ?: Latch.OFF, keyboard)
                }
                for (key in BAR_KEYS) {
                    KeyCap(
                        label = stringResource(key.label),
                        description = stringResource(key.description),
                        container = MaterialTheme.colorScheme.surfaceContainerHighest,
                        content = MaterialTheme.colorScheme.onSurface,
                        onClick = { keyboard.key(key.keysym) },
                    )
                }
            }
        }
    }
}

@Composable
private fun Composing(text: String) {
    Surface(
        color = MaterialTheme.colorScheme.secondaryContainer,
        shape = MaterialTheme.shapes.small,
        modifier = Modifier
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))
            .padding(Spacing.tight)
            .widthIn(max = Spacing.formWidth),
    ) {
        Text(
            text,
            maxLines = 1,
            overflow = TextOverflow.StartEllipsis,
            style = MaterialTheme.typography.bodyLarge,
            modifier = Modifier.padding(horizontal = Spacing.item, vertical = Spacing.tight),
        )
    }
}

// Tapped, on for the next key; held, locked on until tapped again.
@Composable
private fun RowScope.ModifierCap(modifierKey: ModifierKey, latch: Latch, keyboard: SessionKeyboard) {
    val colors = MaterialTheme.colorScheme
    val (container, content) = when (latch) {
        Latch.OFF -> colors.surfaceContainerHighest to colors.onSurface
        Latch.ONCE -> colors.primaryContainer to colors.onPrimaryContainer
        Latch.LOCKED -> colors.primary to colors.onPrimary
    }
    val label = MODIFIER_LABELS.getValue(modifierKey)
    KeyCap(
        label = stringResource(label.label),
        description = stringResource(label.description),
        container = container,
        content = content,
        state = stringResource(
            when (latch) {
                Latch.OFF -> R.string.key_off
                Latch.ONCE -> R.string.key_once
                Latch.LOCKED -> R.string.key_locked
            },
        ),
        locked = latch == Latch.LOCKED,
        onLongClick = { keyboard.lock(modifierKey) },
        onClick = { keyboard.tap(modifierKey) },
    )
}

@Composable
private fun RowScope.KeyCap(
    label: String,
    description: String,
    container: Color,
    content: Color,
    onClick: () -> Unit,
    state: String? = null,
    locked: Boolean = false,
    onLongClick: (() -> Unit)? = null,
) {
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .weight(1f)
            .heightIn(min = Spacing.control)
            .clip(MaterialTheme.shapes.medium)
            .background(container)
            .combinedClickable(
                role = Role.Button,
                onLongClickLabel = onLongClick?.let { stringResource(R.string.key_lock) },
                onLongClick = onLongClick,
                onClick = onClick,
            )
            .semantics {
                contentDescription = description
                if (state != null) stateDescription = state
            },
    ) {
        Text(
            label,
            color = content,
            style = MaterialTheme.typography.titleMedium,
            maxLines = 1,
            modifier = Modifier.clearAndSetSemantics {},
        )
        if (locked) {
            Box(
                Modifier
                    .align(Alignment.BottomCenter)
                    .padding(bottom = Spacing.tight)
                    .size(width = Spacing.item, height = Spacing.lockMark)
                    .background(content, CircleShape),
            )
        }
    }
}

private class Cap(@StringRes val label: Int, @StringRes val description: Int, val keysym: Int = 0)

// In the owner's order, Command first.
private val BAR_MODIFIERS = listOf(ModifierKey.COMMAND, ModifierKey.OPTION, ModifierKey.CONTROL, ModifierKey.SHIFT)

private val MODIFIER_LABELS = mapOf(
    ModifierKey.COMMAND to Cap(R.string.key_command_symbol, R.string.key_command),
    ModifierKey.OPTION to Cap(R.string.key_option_symbol, R.string.key_option),
    ModifierKey.CONTROL to Cap(R.string.key_control_symbol, R.string.key_control),
    ModifierKey.SHIFT to Cap(R.string.key_shift_symbol, R.string.key_shift),
)

private val BAR_KEYS = listOf(
    Cap(R.string.key_escape_label, R.string.key_escape, Keysym.ESCAPE),
    Cap(R.string.key_tab_label, R.string.key_tab, Keysym.TAB),
    Cap(R.string.key_left_symbol, R.string.key_left, Keysym.LEFT),
    Cap(R.string.key_up_symbol, R.string.key_up, Keysym.UP),
    Cap(R.string.key_down_symbol, R.string.key_down, Keysym.DOWN),
    Cap(R.string.key_right_symbol, R.string.key_right, Keysym.RIGHT),
)
