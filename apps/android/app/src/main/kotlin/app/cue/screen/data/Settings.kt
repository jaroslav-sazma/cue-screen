package app.cue.screen.data

import android.util.Log
import androidx.datastore.core.CorruptionException
import androidx.datastore.core.DataStore
import androidx.datastore.core.Serializer
import app.cue.screen.screencore.AccountFields
import app.cue.screen.screencore.AccountKey
import app.cue.screen.screencore.CueAbi
import app.cue.screen.screencore.Endpoint
import app.cue.screen.screencore.FavoriteAccount
import app.cue.screen.screencore.FavoriteMac
import app.cue.screen.screencore.Favorites
import app.cue.screen.screencore.FavoritesChange
import app.cue.screen.screencore.Ipv4Network
import app.cue.screen.screencore.KnownKeys
import app.cue.screen.screencore.QualityChoice
import app.cue.screen.screencore.Refusal
import app.cue.screen.screencore.SessionKind
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.serialization.SerializationException
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import java.io.InputStream
import java.io.OutputStream
import java.util.UUID

// settings.json in the app's own storage, which no backup and no device transfer takes. The
// passwords in it are sealed by the Keystore; the rest is in the clear there. The favourites hold
// no password and no key: those stay with the account and the address they belong to.
@Serializable
data class Settings(
    val form: Form = Form(),
    val pins: List<Pin> = emptyList(),
    val passwords: List<SavedPassword> = emptyList(),
    val favorites: List<FavoriteMac> = emptyList(),
)

// What the connect form showed last; never the password.
@Serializable
data class Form(
    val host: String = "",
    val port: String = "",
    val user: String = "",
    val kind: SessionKind = SessionKind.OWN,
    val quality: QualityChoice = QualityChoice.ADAPTIVE,
    val savePassword: Boolean = false,
)

// The key a Mac presented at its first connection, pinned to the host and port it was reached at.
@Serializable
data class Pin(val host: String, val port: Int, val fingerprint: String)

@Serializable
data class SavedPassword(val host: String, val port: Int, val user: String, val sealed: SealedSecret)

// The GCM IV and the ciphertext, in Base64, and the version of the sealing; only the current one
// opens.
@Serializable
data class SealedSecret(val iv: String, val data: String, val version: Int = VERSION) {
    companion object {
        const val VERSION = 1
    }
}

// A password saved for an account, as far as it can be read.
sealed interface StoredPassword {
    data object None : StoredPassword

    // Can never open, and has been forgotten.
    data object Unreadable : StoredPassword

    // Did not open this time, and is kept.
    data object Unavailable : StoredPassword

    // The caller zeroes the array once the core has its copy.
    class Opened(val password: ByteArray) : StoredPassword
}

data class Account(val host: String, val port: Int, val user: String) {
    fun matches(password: SavedPassword): Boolean =
        password.host == KnownKeys.normalizedHost(host) && password.port == port && password.user == user

    companion object {
        fun of(key: AccountKey): Account = Account(key.host, key.port, key.user)
    }
}

object SettingsSerializer : Serializer<Settings> {

    // What a damaged or edited file may hold is bounded, and what is not a pin or a sealed
    // password is dropped.
    private const val MAX_ENTRIES = 256

    // One for every account the favourites can hold.
    private const val MAX_PASSWORDS = Favorites.MAX_MACS * Favorites.MAX_ACCOUNTS
    private const val MAX_FIELD = 1024
    private const val MAX_IV = 32

    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
        coerceInputValues = true
    }

    override val defaultValue: Settings = Settings()

    override suspend fun readFrom(input: InputStream): Settings =
        try {
            json.decodeFromString<Settings>(input.readBytes().decodeToString()).checked()
        } catch (cause: SerializationException) {
            throw CorruptionException("Could not read the settings", cause)
        } catch (cause: IllegalArgumentException) {
            throw CorruptionException("Could not read the settings", cause)
        }

    override suspend fun writeTo(t: Settings, output: OutputStream) {
        output.write(json.encodeToString(t).encodeToByteArray())
    }

    private fun Settings.checked(): Settings = copy(
        form = form.takeIf { fits(it.host, it.port, it.user) } ?: Form(),
        pins = pins.filter { fits(it.host) && KnownKeys.key(it.fingerprint) != null && it.port in 1..MAX_PORT }
            .take(MAX_ENTRIES),
        passwords = passwords.filter {
            fits(it.host, it.user, it.sealed.data) && it.sealed.iv.length <= MAX_IV && it.port in 1..MAX_PORT
        }.take(MAX_PASSWORDS),
        favorites = Favorites.checked(favorites),
    )

    private fun fits(vararg fields: String): Boolean = fields.all { it.length <= MAX_FIELD }

    private const val MAX_PORT = 65_535
}

// The one place the app reads and changes its settings.
@Suppress("TooManyFunctions") // each change of the settings, which one update makes whole
class SettingsStore(private val store: DataStore<Settings>, private val sealer: PasswordSealer) {

    val savedAccounts: Flow<List<Account>> =
        store.data.map { settings -> settings.passwords.map { Account(it.host, it.port, it.user) } }

    val favorites: Flow<List<FavoriteMac>> = store.data.map { it.favorites }

    // One update for the favourites, their passwords and their pinned keys, so that a Mac removed
    // never leaves its password or its key behind. A password follows its account to another host,
    // port or user, sealed anew for it; one that does not open is dropped, as it would be anyway.
    // Null once made; a refused change leaves everything as it was.
    suspend fun changeFavorites(change: (List<FavoriteMac>) -> FavoritesChange): Refusal? {
        var refused: Refusal? = null
        store.updateData { settings ->
            val changed = change(settings.favorites)
            refused = changed.refused
            if (refused != null) return@updateData settings
            var passwords = settings.passwords
            changed.moves.forEach { move ->
                val from = Account.of(move.from)
                val to = Account.of(move.to)
                val moved = passwords.firstOrNull(from::matches)?.let { resealed(it, from, to) }
                passwords = passwords.filterNot(to::matches) + listOfNotNull(moved)
            }
            val unused = changed.unusedPasswords.map(Account::of) - changed.moves.map { Account.of(it.to) }.toSet()
            settings.copy(
                favorites = changed.macs,
                passwords = passwords.filterNot { saved -> unused.any { it.matches(saved) } },
                pins = settings.pins.filterNot { Endpoint(it.host, it.port) in changed.unusedPins },
            )
        }
        return refused
    }

    // The Mac and the account the list holds for them afterwards, null past its limits.
    suspend fun includeFavorite(host: String, port: Int, fields: AccountFields): Pair<FavoriteMac, FavoriteAccount>? {
        changeFavorites { Favorites.include(it, host, port, fields) { UUID.randomUUID().toString() } }
        val macs = store.data.first().favorites
        val mac = macs.firstOrNull { it.isAt(host, port) } ?: return null
        return mac.accounts.firstOrNull { it.user == fields.user }?.let { mac to it }
    }

    suspend fun rememberDisplay(accountId: String, display: Int?) {
        store.updateData { it.copy(favorites = Favorites.rememberDisplay(it.favorites, accountId, display)) }
    }

    suspend fun learnNetwork(macId: String, reachedAt: Endpoint, network: Ipv4Network) {
        store.updateData { it.copy(favorites = Favorites.learnNetwork(it.favorites, macId, reachedAt, network)) }
    }

    private suspend fun resealed(saved: SavedPassword, from: Account, to: Account): SavedPassword? {
        val opened = sealer.open(saved.sealed, from) as? Unsealed.Opened ?: return null
        val sealed = try {
            sealer.seal(opened.plain, to)
        } finally {
            opened.plain.fill(0)
        }
        return sealed?.let { SavedPassword(KnownKeys.normalizedHost(to.host), to.port, to.user, it) }
    }

    suspend fun form(): Form = store.data.first().form

    suspend fun hasSavedPassword(account: Account): Boolean = store.data.first().passwords.any(account::matches)

    suspend fun saveForm(form: Form) {
        store.updateData { it.copy(form = form) }
    }

    suspend fun pinnedKey(host: String, port: Int): ByteArray? {
        val normalized = KnownKeys.normalizedHost(host)
        val pin = store.data.first().pins.firstOrNull { it.host == normalized && it.port == port }
        return pin?.let { KnownKeys.key(it.fingerprint) }?.takeIf { it.size == CueAbi.KEY_LEN }
    }

    suspend fun pin(host: String, port: Int, key: ByteArray) {
        val pin = Pin(KnownKeys.normalizedHost(host), port, KnownKeys.fingerprint(key))
        store.updateData { settings ->
            settings.copy(pins = settings.pins.filterNot { it.host == pin.host && it.port == port } + pin)
        }
    }

    suspend fun forgetPin(host: String, port: Int) {
        val normalized = KnownKeys.normalizedHost(host)
        store.updateData { settings ->
            settings.copy(pins = settings.pins.filterNot { it.host == normalized && it.port == port })
        }
    }

    // Sealed at once, so that the plain password lives no longer than the login needs it.
    suspend fun seal(password: ByteArray, account: Account): SealedSecret? = sealer.seal(password, account)

    suspend fun savePassword(account: Account, sealed: SealedSecret) {
        val saved = SavedPassword(KnownKeys.normalizedHost(account.host), account.port, account.user, sealed)
        store.updateData { settings ->
            settings.copy(passwords = settings.passwords.filterNot(account::matches) + saved)
        }
    }

    suspend fun openPassword(account: Account): StoredPassword {
        val saved = store.data.first().passwords.firstOrNull(account::matches) ?: return StoredPassword.None
        return when (val opened = sealer.open(saved.sealed, account)) {
            is Unsealed.Opened -> StoredPassword.Opened(opened.plain)
            Unsealed.Failed -> StoredPassword.Unavailable
            Unsealed.Invalid -> {
                Log.w(TAG, "A saved password cannot be opened and is forgotten")
                forgetPassword(account)
                StoredPassword.Unreadable
            }
        }
    }

    suspend fun forgetPassword(account: Account) {
        store.updateData { settings -> settings.copy(passwords = settings.passwords.filterNot(account::matches)) }
    }

    private companion object {
        const val TAG = "CueScreen"
    }
}
