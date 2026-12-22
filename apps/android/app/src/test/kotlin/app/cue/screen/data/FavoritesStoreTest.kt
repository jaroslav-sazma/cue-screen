package app.cue.screen.data

import androidx.datastore.core.DataStore
import app.cue.screen.screencore.AccountFields
import app.cue.screen.screencore.FavoriteAccount
import app.cue.screen.screencore.FavoriteMac
import app.cue.screen.screencore.Favorites
import app.cue.screen.screencore.KnownKeys
import app.cue.screen.screencore.MacFields
import app.cue.screen.screencore.QualityChoice
import app.cue.screen.screencore.SessionKind
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import java.util.Base64

// The favourites with what goes with them in one update: the passwords of their accounts and the
// keys pinned to their addresses.
class FavoritesStoreTest {

    @Test
    fun `removing a Mac forgets its accounts' passwords and its key, and nothing else`() = store {
        save(ALICE, "secret")
        save(OTHER, "other")
        pin(HOST)
        pin("other.local")

        settings.changeFavorites { Favorites.removeMac(it, MAC) }

        assertEquals(emptyList<FavoriteMac>(), data.value.favorites)
        assertEquals(listOf("other.local"), data.value.passwords.map { it.host })
        assertEquals(listOf("other.local"), data.value.pins.map { it.host })
    }

    @Test
    fun `a Mac given another address takes its passwords along, sealed for it`() = store {
        save(ALICE, "secret")
        pin(HOST)

        settings.changeFavorites { Favorites.editMac(it, MAC, MacFields("", "192.168.1.9", 5901, null, null)) }

        val moved = Account("192.168.1.9", 5901, "alice")
        assertEquals("secret", opened(moved))
        assertNull(opened(ALICE))
        assertEquals(1, data.value.passwords.size)
        assertTrue(data.value.pins.isEmpty(), "the key was pinned to the old address")
    }

    @Test
    fun `turning saving off forgets the password`() = store {
        save(ALICE, "secret")

        settings.changeFavorites {
            Favorites.editAccount(it, ACCOUNT, AccountFields("alice", SessionKind.OWN, QualityChoice.ADAPTIVE, false))
        }

        assertTrue(data.value.passwords.isEmpty())
    }

    @Test
    fun `a password that does not open is dropped rather than moved`() = store {
        save(ALICE, "secret")
        sealer.unreadable = true

        settings.changeFavorites {
            Favorites.editAccount(it, ACCOUNT, AccountFields("alicia", SessionKind.OWN, QualityChoice.ADAPTIVE, true))
        }

        assertTrue(data.value.passwords.isEmpty())
    }

    @Test
    fun `a Mac connected to once is added to the list once`() = store(favorites = emptyList()) {
        val fields = AccountFields("bob", SessionKind.CONSOLE, QualityChoice.FULL, savePassword = false)

        val (mac, account) = checkNotNull(settings.includeFavorite("Studio.local", 5900, fields))
        val adaptive = fields.copy(quality = QualityChoice.ADAPTIVE)
        val again = checkNotNull(settings.includeFavorite("studio.local.", 5900, adaptive))

        assertEquals("Studio.local", mac.host)
        assertEquals(account.id, again.second.id)
        assertEquals(QualityChoice.ADAPTIVE, again.second.quality)
        assertEquals(1, data.value.favorites.size)
    }

    @Test
    fun `the display chosen is kept with its account`() = store {
        settings.rememberDisplay(ACCOUNT, 7)

        assertEquals(7, data.value.favorites.single().accounts.single().display)
    }

    private class Harness(val data: MemoryStore, val sealer: FakeSealer, val settings: SettingsStore) {
        suspend fun save(account: Account, password: String) {
            settings.savePassword(account, checkNotNull(sealer.seal(password.toByteArray(), account)))
        }

        suspend fun pin(host: String) = settings.pin(host, PORT, ByteArray(32))

        suspend fun opened(account: Account): String? = data.value.passwords.firstOrNull(account::matches)
            ?.let { (sealer.open(it.sealed, account) as? Unsealed.Opened)?.plain?.decodeToString() }
    }

    private fun store(
        favorites: List<FavoriteMac> = listOf(
            FavoriteMac(MAC, host = HOST, accounts = listOf(FavoriteAccount(ACCOUNT, "alice", savePassword = true))),
        ),
        test: suspend Harness.() -> Unit,
    ) = runBlocking {
        val data = MemoryStore(Settings(favorites = favorites))
        val sealer = FakeSealer()
        Harness(data, sealer, SettingsStore(data, sealer)).test()
    }

    private class MemoryStore(initial: Settings) : DataStore<Settings> {
        private val state = MutableStateFlow(initial)
        val value: Settings get() = state.value
        override val data: Flow<Settings> = state

        override suspend fun updateData(transform: suspend (t: Settings) -> Settings): Settings =
            transform(state.value).also { state.value = it }
    }

    // Binds the account as the Keystore's sealing does, without any secrecy.
    private class FakeSealer : PasswordSealer {
        var unreadable = false

        override suspend fun seal(plain: ByteArray, account: Account): SealedSecret =
            SealedSecret(bound(account), Base64.getEncoder().encodeToString(plain))

        override suspend fun open(sealed: SealedSecret, account: Account): Unsealed =
            if (unreadable || sealed.iv != bound(account)) {
                Unsealed.Invalid
            } else {
                Unsealed.Opened(Base64.getDecoder().decode(sealed.data))
            }

        private fun bound(account: Account) =
            "${KnownKeys.normalizedHost(account.host)}:${account.port}:${account.user}"
    }

    private companion object {
        const val MAC = "mac"
        const val ACCOUNT = "account"
        const val HOST = "mac.local"
        const val PORT = 5900
        val ALICE = Account(HOST, PORT, "alice")
        val OTHER = Account("other.local", PORT, "alice")
    }
}
