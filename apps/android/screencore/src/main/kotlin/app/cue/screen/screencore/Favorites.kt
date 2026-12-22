package app.cue.screen.screencore

import kotlinx.serialization.Serializable

// An account the user connects to a favourite Mac with. Its password, when the user chose to save
// it, is kept apart from the favourites, sealed, under the Mac's host and port and the user name.
@Serializable
data class FavoriteAccount(
    val id: String,
    val user: String,
    val kind: SessionKind = SessionKind.OWN,
    val quality: QualityChoice = QualityChoice.ADAPTIVE,
    val savePassword: Boolean = false,
    // The display the account's sessions show, as DisplayChoice remembers it: null for the main one.
    val display: Int? = null,
)

@Serializable
data class FavoriteMac(
    val id: String,
    val name: String = "",
    val host: String,
    val port: Int = ConnectRequest.DEFAULT_PORT,
    // The instance name the Mac advertises over Bonjour, as the system's picker found it.
    val bonjourName: String? = null,
    // Typed by the user, for Wake-on-LAN, which goes only to the IPv4 network learned after a login
    // there: a.b.c.d/p.
    val hardwareAddress: String? = null,
    val wakeNetwork: String? = null,
    val accounts: List<FavoriteAccount> = emptyList(),
) {
    val title: String get() = name.ifBlank { host }

    val endpoint: Endpoint get() = Endpoint(KnownKeys.normalizedHost(host), port)

    val macAddress: MacAddress? get() = hardwareAddress?.let(MacAddress::parse)

    val network: Ipv4Network? get() = wakeNetwork?.let(Ipv4Network::parse)

    fun isAt(host: String, port: Int): Boolean = endpoint == Endpoint(KnownKeys.normalizedHost(host), port)

    fun passwordKey(account: FavoriteAccount): AccountKey = AccountKey(endpoint.host, port, account.user)
}

// Where a Mac was reached, which its pinned key belongs to; the host as KnownKeys normalizes it.
data class Endpoint(val host: String, val port: Int)

// Whose password it is.
data class AccountKey(val host: String, val port: Int, val user: String)

// What the user edits of a Mac; the rest, its accounts and what a session learned, stays.
data class MacFields(
    val name: String,
    val host: String,
    val port: Int,
    val bonjourName: String?,
    val hardwareAddress: MacAddress?,
)

data class AccountFields(
    val user: String,
    val kind: SessionKind,
    val quality: QualityChoice,
    val savePassword: Boolean,
)

// The password of an account whose Mac's host or port, or whose user, changed.
data class PasswordMove(val from: AccountKey, val to: AccountKey)

// Why a change left the favourites as they were. A password is saved under the Mac's address and
// the user name, so two Macs at one address, or two accounts of one user on a Mac, would share one.
enum class Refusal { ADDRESS_TAKEN, USER_TAKEN }

// A change of the favourites and what it means for the passwords and the pinned keys: a password
// goes with its account, following it when the account's host, port or user changes, before the
// passwords no account uses any more go; a pinned key belongs to an address, which goes once no
// favourite is at it.
data class FavoritesChange(
    val macs: List<FavoriteMac>,
    val moves: List<PasswordMove> = emptyList(),
    val unusedPasswords: Set<AccountKey> = emptySet(),
    val unusedPins: Set<Endpoint> = emptySet(),
    val refused: Refusal? = null,
)

@Suppress("TooManyFunctions") // the favourites' whole model, as FavoritesLibrary is on macOS
object Favorites {
    const val MAX_MACS = 256
    const val MAX_ACCOUNTS = 32
    const val MAX_NAME = 256
    const val MAX_ID = 64

    fun mac(macs: List<FavoriteMac>, id: String): FavoriteMac? = macs.firstOrNull { it.id == id }

    fun macOfAccount(macs: List<FavoriteMac>, id: String): FavoriteMac? =
        macs.firstOrNull { mac -> mac.accounts.any { it.id == id } }

    fun account(macs: List<FavoriteMac>, id: String): FavoriteAccount? =
        macOfAccount(macs, id)?.accounts?.firstOrNull { it.id == id }

    // What a file held, within the limits: a Mac or an account that cannot be told apart or
    // connected to is dropped, and an optional value outside its limits falls back.
    fun checked(macs: List<FavoriteMac>): List<FavoriteMac> {
        val macIds = mutableSetOf<String>()
        val endpoints = mutableSetOf<Endpoint>()
        val accountIds = mutableSetOf<String>()
        return macs.filter { it.id.isId() && it.reachable() && macIds.add(it.id) && endpoints.add(it.endpoint) }
            .take(MAX_MACS)
            .map { mac ->
                val users = mutableSetOf<String>()
                val accounts = mac.accounts
                    .filter { it.id.isId() && it.user.isUser() && accountIds.add(it.id) && users.add(it.user) }
                    .take(MAX_ACCOUNTS)
                val address = mac.macAddress
                mac.copy(
                    name = mac.name.visible().truncated(MAX_NAME),
                    bonjourName = Discovery.bonjourName(mac.bonjourName),
                    hardwareAddress = address?.text,
                    wakeNetwork = mac.network?.text?.takeIf { address != null },
                    accounts = accounts,
                )
            }
    }

    // Refused past the limit of Macs.
    fun addMac(macs: List<FavoriteMac>, id: String, fields: MacFields, account: FavoriteAccount?): FavoritesChange =
        when {
            macs.size >= MAX_MACS || mac(macs, id) != null -> FavoritesChange(macs)
            addressTaken(macs, id, fields) -> FavoritesChange(macs, refused = Refusal.ADDRESS_TAKEN)
            else -> {
                val mac = FavoriteMac(id = id, host = fields.host, port = fields.port).with(fields)
                change(macs, macs + mac.copy(accounts = listOfNotNull(account)))
            }
        }

    // A Mac given another address may be another Mac: the network its hardware address was found on
    // no longer applies, and neither does that of a hardware address changed.
    fun editMac(macs: List<FavoriteMac>, id: String, fields: MacFields): FavoritesChange {
        if (addressTaken(macs, id, fields)) return FavoritesChange(macs, refused = Refusal.ADDRESS_TAKEN)
        return change(macs, macs.map { mac -> if (mac.id == id) mac.with(fields) else mac })
    }

    fun removeMac(macs: List<FavoriteMac>, id: String): FavoritesChange = change(macs, macs.filterNot { it.id == id })

    fun addAccount(macs: List<FavoriteMac>, macId: String, account: FavoriteAccount): FavoritesChange {
        val mac = mac(macs, macId)
        return when {
            mac == null || mac.accounts.size >= MAX_ACCOUNTS || account(macs, account.id) != null ->
                FavoritesChange(macs)
            mac.accounts.any { it.user == account.user } -> FavoritesChange(macs, refused = Refusal.USER_TAKEN)
            else -> change(macs, macs.map { if (it.id == macId) it.copy(accounts = it.accounts + account) else it })
        }
    }

    fun editAccount(macs: List<FavoriteMac>, id: String, fields: AccountFields): FavoritesChange {
        val taken = macOfAccount(macs, id)?.accounts.orEmpty().any { it.id != id && it.user == fields.user }
        if (taken) return FavoritesChange(macs, refused = Refusal.USER_TAKEN)
        return change(
            macs,
            macs.updateAccount(id) {
                it.copy(
                    user = fields.user,
                    kind = fields.kind,
                    quality = fields.quality,
                    savePassword = fields.savePassword,
                )
            },
        )
    }

    fun removeAccount(macs: List<FavoriteMac>, id: String): FavoritesChange =
        change(macs, macs.map { mac -> mac.copy(accounts = mac.accounts.filterNot { it.id == id }) })

    // A Mac connected to by its address, added to the list unless it is there already: an account
    // of the same user there takes the choices made, and the Mac takes the account otherwise.
    fun include(
        macs: List<FavoriteMac>,
        host: String,
        port: Int,
        fields: AccountFields,
        ids: () -> String,
    ): FavoritesChange {
        val mac = macs.firstOrNull { it.isAt(host, port) }
        val account = mac?.accounts?.firstOrNull { it.user == fields.user }
        val added = FavoriteAccount(ids(), fields.user, fields.kind, fields.quality, fields.savePassword)
        return when {
            account != null -> editAccount(macs, account.id, fields)
            mac != null -> addAccount(macs, mac.id, added)
            else -> addMac(macs, ids(), MacFields("", host, port, null, null), added)
        }
    }

    fun rememberDisplay(macs: List<FavoriteMac>, accountId: String, display: Int?): List<FavoriteMac> =
        macs.updateAccount(accountId) { it.copy(display = display) }

    // What a session learned applies only while the Mac keeps the address the session reached: one
    // the user gave another address meanwhile may be another Mac. Only a Mac with a hardware address
    // keeps a network, the one its address goes to.
    fun learnNetwork(
        macs: List<FavoriteMac>,
        id: String,
        reachedAt: Endpoint,
        network: Ipv4Network,
    ): List<FavoriteMac> = macs.map { mac ->
        if (mac.id == id && mac.isAt(reachedAt.host, reachedAt.port) && mac.macAddress != null) {
            mac.copy(wakeNetwork = network.text)
        } else {
            mac
        }
    }

    private fun FavoriteMac.with(fields: MacFields): FavoriteMac {
        val moved = !isAt(fields.host, fields.port)
        val address = fields.hardwareAddress?.text
        return copy(
            name = fields.name.visible().trim().truncated(MAX_NAME),
            host = fields.host,
            port = fields.port,
            bonjourName = Discovery.bonjourName(fields.bonjourName),
            hardwareAddress = address,
            wakeNetwork = wakeNetwork.takeUnless { moved || address != hardwareAddress },
        )
    }

    private fun addressTaken(macs: List<FavoriteMac>, id: String, fields: MacFields): Boolean =
        macs.any { it.id != id && it.isAt(fields.host, fields.port) }

    // A name is shown on one line; a cut never leaves half of a surrogate pair.
    private fun String.visible(): String = filterNot(Char::isISOControl)

    private fun String.truncated(max: Int): String =
        if (length <= max) this else take(if (this[max - 1].isHighSurrogate()) max - 1 else max)

    private fun List<FavoriteMac>.updateAccount(id: String, change: (FavoriteAccount) -> FavoriteAccount) =
        map { mac -> mac.copy(accounts = mac.accounts.map { if (it.id == id) change(it) else it }) }

    // Only an account that saves its password has one in use.
    private fun change(before: List<FavoriteMac>, after: List<FavoriteMac>): FavoritesChange {
        val passwordsBefore = before.passwordKeys()
        val passwordsAfter = after.passwordKeys()
        val moves = passwordsBefore.mapNotNull { (id, old) ->
            passwordsAfter[id]?.takeIf { it != old }?.let { PasswordMove(old, it) }
        }
        return FavoritesChange(
            macs = after,
            moves = moves,
            unusedPasswords = passwordsBefore.values.toSet() - passwordsAfter.values.toSet(),
            unusedPins = before.map { it.endpoint }.toSet() - after.map { it.endpoint }.toSet(),
        )
    }

    private fun List<FavoriteMac>.passwordKeys(): Map<String, AccountKey> =
        flatMap { mac -> mac.accounts.filter { it.savePassword }.map { it.id to mac.passwordKey(it) } }.toMap()

    private fun String.isId(): Boolean = isNotBlank() && length <= MAX_ID

    private fun String.isUser(): Boolean = isNotBlank() && trim() == this && utf8Size() <= ConnectRequest.MAX_USER_BYTES

    private fun FavoriteMac.reachable(): Boolean =
        ConnectRequest.isValidHost(host) && host.utf8Size() <= ConnectRequest.MAX_HOST_BYTES &&
            port in 1..ConnectRequest.MAX_PORT
}
