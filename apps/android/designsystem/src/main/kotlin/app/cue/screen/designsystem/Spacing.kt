package app.cue.screen.designsystem

import androidx.compose.ui.unit.dp

// The app's dimensions: feature code takes its spacing from here rather than writing numbers.
object Spacing {
    val screen = 16.dp
    val item = 12.dp
    val tight = 4.dp
    val formWidth = 560.dp

    // Above each Mac in the list, and above a group of fields.
    val section = 24.dp

    // Below the list, so that its last row clears the floating action button.
    val listEnd = 96.dp

    // A control over the picture, such as the keyboard's button: Material's minimum touch target.
    val control = 48.dp

    // The mark under a modifier locked on the special keys' bar.
    val lockMark = 3.dp

    // How far three fingers go before their swipe is clear, and how near an edge of the picture a
    // drag's finger moves the picture.
    val swipe = 48.dp
    val edgePan = 40.dp
}
