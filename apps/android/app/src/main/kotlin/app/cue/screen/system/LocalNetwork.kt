package app.cue.screen.system

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.LifecycleResumeEffect

// Android 17 blocks every connection to the local network without it, answering one with a
// timeout; the lookup of a .local name fails as well. A VPN's addresses are not affected.
const val LOCAL_NETWORK_PERMISSION: String = Manifest.permission.ACCESS_LOCAL_NETWORK

fun localNetworkGranted(context: Context): Boolean =
    context.checkSelfPermission(LOCAL_NETWORK_PERMISSION) == PackageManager.PERMISSION_GRANTED

// Read again each time the app comes back, from the system's settings among other places.
@Composable
fun rememberLocalNetworkGranted(): Boolean {
    val context = LocalContext.current
    var granted by remember { mutableStateOf(localNetworkGranted(context)) }
    LifecycleResumeEffect(context) {
        granted = localNetworkGranted(context)
        onPauseOrDispose { }
    }
    return granted
}

// After a denial the system asks no more: the switch is in the app's page of the settings.
fun appSettingsIntent(context: Context): Intent =
    Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null))
