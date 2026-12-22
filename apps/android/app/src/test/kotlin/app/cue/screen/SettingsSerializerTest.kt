package app.cue.screen

import androidx.datastore.core.CorruptionException
import app.cue.screen.data.Form
import app.cue.screen.data.Pin
import app.cue.screen.data.SavedPassword
import app.cue.screen.data.SealedSecret
import app.cue.screen.data.Settings
import app.cue.screen.data.SettingsSerializer
import app.cue.screen.screencore.FavoriteAccount
import app.cue.screen.screencore.FavoriteMac
import app.cue.screen.screencore.KnownKeys
import app.cue.screen.screencore.QualityChoice
import app.cue.screen.screencore.SessionKind
import kotlinx.coroutines.runBlocking
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.assertThrows
import java.io.ByteArrayOutputStream

class SettingsSerializerTest {

    private suspend fun roundTrip(settings: Settings): Settings {
        val out = ByteArrayOutputStream()
        SettingsSerializer.writeTo(settings, out)
        return SettingsSerializer.readFrom(out.toByteArray().inputStream())
    }

    private suspend fun read(json: String): Settings = SettingsSerializer.readFrom(json.byteInputStream())

    @Test
    fun `settings come back as they were written`() = runBlocking {
        val settings = Settings(
            form = Form("mac.local", "5901", "alice", SessionKind.CONSOLE, QualityChoice.FULL, savePassword = true),
            pins = listOf(Pin("mac.local", 5901, KnownKeys.fingerprint(ByteArray(32) { it.toByte() }))),
            passwords = listOf(
                SavedPassword("mac.local", 5901, "alice", SealedSecret("aXY=", "ZGF0YQ==", SealedSecret.VERSION)),
            ),
        )
        assertEquals(settings, roundTrip(settings))
    }

    @Test
    fun `what is not a pin or a port is dropped and unknown values fall back`() = runBlocking {
        val settings = read(
            """
            {"form": {"host": "mac.local", "kind": "NEITHER"},
             "pins": [{"host": "a", "port": 5900, "fingerprint": "SHA256:00"},
                      {"host": "b", "port": 0, "fingerprint": "${KnownKeys.fingerprint(ByteArray(32))}"},
                      {"host": "c", "port": 5900, "fingerprint": "${KnownKeys.fingerprint(ByteArray(32))}"}],
             "future": true}
            """.trimIndent(),
        )
        assertEquals(SessionKind.OWN, settings.form.kind)
        assertEquals(listOf("c"), settings.pins.map { it.host })
    }

    @Test
    fun `a saved password with an oversized field is dropped`() =
        runBlocking {
            val long = "x".repeat(LONGER_THAN_A_FIELD)
            fun saved(host: String = "mac.local", user: String = "alice", iv: String = "aXY=") =
                """{"host": "$host", "port": 5900, "user": "$user", "sealed": {"iv": "$iv", "data": "ZA=="}}"""
            val settings = read(
                """
                {"passwords": [${saved(host = long)}, ${saved(user = long)}, ${saved(iv = "x".repeat(33))},
                               {"host": "h", "port": 5900, "user": "u", "sealed": {"iv": "aXY=", "data": "$long"}},
                               ${saved()}],
                 "pins": [{"host": "$long", "port": 5900, "fingerprint": "${KnownKeys.fingerprint(ByteArray(32))}"}]}
                """.trimIndent(),
            )
            assertEquals(listOf("mac.local"), settings.passwords.map { it.host })
            assertEquals(emptyList<Any>(), settings.pins)
        }

    @Test
    fun `the favourites come back as they were written`() = runBlocking {
        val settings = Settings(
            favorites = listOf(
                FavoriteMac(
                    id = "m1",
                    name = "Studio",
                    host = "studio.local",
                    port = 5901,
                    bonjourName = "Studio",
                    hardwareAddress = "a4:83:e7:01:02:03",
                    wakeNetwork = "192.168.1.0/24",
                    accounts = listOf(
                        FavoriteAccount("a1", "alice", SessionKind.CONSOLE, QualityChoice.FULL, true, display = 7),
                    ),
                ),
            ),
        )
        assertEquals(settings, roundTrip(settings))
    }

    @Test
    fun `favourites a file cannot hold are dropped, and a file without them reads as before`() = runBlocking {
        val settings = read(
            """
            {"favorites": [{"id": "m1", "host": "studio.local", "hardwareAddress": "nonsense",
                            "accounts": [{"id": "a1", "user": "alice", "quality": "BEST"}, {"id": "a2", "user": ""}]},
                           {"id": "m2", "host": "has space"}]}
            """.trimIndent(),
        )
        val mac = settings.favorites.single()
        assertEquals(null, mac.hardwareAddress)
        assertEquals(listOf("alice"), mac.accounts.map { it.user })
        assertEquals(QualityChoice.ADAPTIVE, mac.accounts.single().quality)
        assertEquals(emptyList<FavoriteMac>(), read("""{"form": {"host": "mac.local"}}""").favorites)
    }

    @Test
    fun `a damaged file is reported as such`() {
        assertThrows<CorruptionException> { runBlocking { read("{not json") } }
    }

    private companion object {
        const val LONGER_THAN_A_FIELD = 1025
    }
}
