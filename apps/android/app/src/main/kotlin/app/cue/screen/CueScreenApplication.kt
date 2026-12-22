package app.cue.screen

import android.app.Application
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import androidx.datastore.core.DataStoreFactory
import androidx.datastore.core.handlers.ReplaceFileCorruptionHandler
import androidx.datastore.dataStoreFile
import app.cue.screen.data.PasswordCipher
import app.cue.screen.data.SettingsSerializer
import app.cue.screen.data.SettingsStore
import app.cue.screen.session.SessionController
import app.cue.screen.system.LocalLinks
import app.cue.screen.system.MacDiscovery
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.SupervisorJob

class CueScreenApplication : Application() {

    val settings: SettingsStore by lazy {
        val store = DataStoreFactory.create(
            serializer = SettingsSerializer,
            // Without it an unreadable file fails every read, and the app with it, for good.
            corruptionHandler = ReplaceFileCorruptionHandler { SettingsSerializer.defaultValue },
            scope = CoroutineScope(Dispatchers.IO + SupervisorJob()),
            produceFile = { dataStoreFile(SETTINGS_FILE) },
        )
        SettingsStore(store, PasswordCipher)
    }

    private val links: LocalLinks by lazy { LocalLinks(this) }

    val sessions: SessionController by lazy { SessionController(MainScope(), settings, link = links) }

    val discovery: MacDiscovery by lazy { MacDiscovery(this) }

    // The app's start and stop, not an activity's: the process stops a moment after its last
    // activity, so a rotation, which recreates the activity, leaves the stream running. The
    // networks this device is on are followed only meanwhile.
    override fun onCreate() {
        super.onCreate()
        ProcessLifecycleOwner.get().lifecycle.addObserver(
            object : DefaultLifecycleObserver {
                override fun onStart(owner: LifecycleOwner) {
                    links.start()
                    sessions.foreground()
                }

                override fun onStop(owner: LifecycleOwner) {
                    sessions.background()
                    links.stop()
                }
            },
        )
    }

    private companion object {
        const val SETTINGS_FILE = "settings.json"
    }
}
