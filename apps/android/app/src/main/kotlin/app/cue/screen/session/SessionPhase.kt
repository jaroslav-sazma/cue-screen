package app.cue.screen.session

import app.cue.screen.data.Account
import app.cue.screen.screencore.ConnectRequest
import app.cue.screen.screencore.CueState
import app.cue.screen.screencore.FavoriteAccount
import app.cue.screen.screencore.FavoriteMac
import app.cue.screen.screencore.Favorites
import app.cue.screen.screencore.Ipv4Network
import app.cue.screen.screencore.MacAddress
import app.cue.screen.screencore.QualityChoice
import app.cue.screen.screencore.RemoteLayout
import app.cue.screen.screencore.SessionEnd
import app.cue.screen.screencore.SessionKind

data class Target(
    val request: ConnectRequest,
    val kind: SessionKind,
    val quality: QualityChoice,
    val savePassword: Boolean,
    // The favourite the session connects to, null for a Mac connected to once.
    val favorite: Favorite? = null,
) {
    val account: Account get() = Account(request.host, request.port, request.user)

    companion object {
        fun of(macs: List<FavoriteMac>, accountId: String): Target? {
            val mac = Favorites.macOfAccount(macs, accountId) ?: return null
            return mac.accounts.firstOrNull { it.id == accountId }?.let { of(mac, it) }
        }

        // Checked as the connect form checks it, but for the password, which is not known yet.
        fun of(mac: FavoriteMac, account: FavoriteAccount): Target? {
            val checked = ConnectRequest.check(mac.host, mac.port, account.user, account.kind, passwordBytes = 0)
            val request = (checked as? ConnectRequest.Checked.Valid)?.request ?: return null
            val favorite = Favorite(
                macId = mac.id,
                accountId = account.id,
                display = account.display,
                bonjourName = mac.bonjourName,
                hardwareAddress = mac.macAddress,
                wakeNetwork = mac.network,
            )
            return Target(request, account.kind, account.quality, account.savePassword, favorite)
        }
    }
}

// What a favourite brings to its session beyond the connection: the display last chosen, and how to
// wake the Mac.
data class Favorite(
    val macId: String,
    val accountId: String,
    val display: Int? = null,
    val bonjourName: String? = null,
    val hardwareAddress: MacAddress? = null,
    val wakeNetwork: Ipv4Network? = null,
)

enum class ConnectionState {
    // The app's own: a connection failed while the Mac may be waking, and is tried again soon.
    WAKING,
    CONNECTING,
    LOGGING_IN,
    AWAITING_APPROVAL,
    RECONNECTING,
    STREAMING,
    NOT_RESPONDING,
    ;

    companion object {
        fun of(code: Int): ConnectionState? = when (code) {
            CueState.CONNECTING -> CONNECTING
            CueState.LOGGING_IN -> LOGGING_IN
            CueState.AWAITING_APPROVAL -> AWAITING_APPROVAL
            CueState.RECONNECTING -> RECONNECTING
            CueState.STREAMING -> STREAMING
            CueState.NOT_RESPONDING -> NOT_RESPONDING
            else -> null
        }
    }
}

sealed interface SessionPhase {

    data object Idle : SessionPhase

    data class Active(
        val target: Target,
        val state: ConnectionState = ConnectionState.CONNECTING,
        // The fingerprint of a key the user has not yet trusted or refused.
        val keyPrompt: String? = null,
        val macName: String? = null,
        // The renderer's view of the session, one for each connection.
        val feed: PictureFeed = PictureFeed(),
        // The framebuffer's size as the session began, until a layout tells it.
        val framebufferWidth: Int = 0,
        val framebufferHeight: Int = 0,
        val layout: RemoteLayout? = null,
        // The user asked to save the password typed, and it could not be sealed.
        val passwordNotSaved: Boolean = false,
    ) : SessionPhase

    // The app left the screen and the session with it. It connects again to the same Mac when the
    // app comes back, with the saved password; without one it waits for the password to be typed.
    data class Away(val target: Target, val needsPassword: Boolean = false) : SessionPhase

    data class Ended(
        val target: Target,
        val end: SessionEnd,
        // The core's CueEnd, which the message of an end it has no words for names.
        val code: Int,
        // A saved password the Mac refused, which is forgotten.
        val savedPasswordRefused: Boolean = false,
        // A saved password that did not open, which is forgotten; nothing was sent to the Mac.
        val savedPasswordUnreadable: Boolean = false,
        // A saved password that did not open this time, which is kept; nothing was sent to the Mac.
        val savedPasswordUnavailable: Boolean = false,
    ) : SessionPhase
}
