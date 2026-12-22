package app.cue.screen

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import app.cue.screen.designsystem.CueTheme
import app.cue.screen.ui.CueScreenApp

class MainActivity : ComponentActivity() {

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val app = application as CueScreenApplication
        setContent {
            CueTheme {
                CueScreenApp(settings = app.settings, sessions = app.sessions, discovery = app.discovery)
            }
        }
    }
}
