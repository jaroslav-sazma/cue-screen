package app.cue.screen.designsystem

import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext

fun reducedMotionAt(animatorDurationScale: Float): Boolean = animatorDurationScale <= 0f

// The system's "Remove animations" sets the animator duration scale to 0.
@Composable
fun rememberReducedMotion(): Boolean {
    val resolver = LocalContext.current.contentResolver
    return remember(resolver) {
        reducedMotionAt(Settings.Global.getFloat(resolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f))
    }
}
