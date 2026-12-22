package app.cue.screen.system

import android.content.Context
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.util.Log
import app.cue.screen.screencore.Ipv4Network
import app.cue.screen.screencore.MacAddress
import app.cue.screen.screencore.WakeOnLan
import app.cue.screen.session.LocalLink
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.IOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.util.concurrent.ConcurrentHashMap

// The Wi-Fi and Ethernet networks this device is on, as the system reports them while the app is
// in front: callbacks, never a query that polls. A VPN in front of them, such as Tailscale, hides
// none of them. Android 17 lets no app read the neighbour table, neither /proc/net/arp nor netlink,
// so a Mac's hardware address cannot be learned as the macOS app learns it; only the network the
// Mac is on is, from the addresses its name resolves to after a login.
class LocalLinks(context: Context) : LocalLink {

    private val connectivity = context.getSystemService(ConnectivityManager::class.java)
    private val links = ConcurrentHashMap<Network, LinkProperties>()
    private var watching = false

    @Volatile private var reported = false

    private val callback = object : ConnectivityManager.NetworkCallback() {
        override fun onLinkPropertiesChanged(network: Network, linkProperties: LinkProperties) {
            links[network] = linkProperties
            reported = true
        }

        override fun onLost(network: Network) {
            links.remove(network)
            reported = true
        }
    }

    // A home network may have no internet, and is still the Mac's.
    private val request = NetworkRequest.Builder()
        .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
        .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
        .addTransportType(NetworkCapabilities.TRANSPORT_ETHERNET)
        .build()

    // The app's start and stop, as the process reports them.
    fun start() {
        if (watching) return
        watching = true
        connectivity?.registerNetworkCallback(request, callback)
    }

    fun stop() {
        if (!watching) return
        watching = false
        connectivity?.unregisterNetworkCallback(callback)
        links.clear()
        reported = false
    }

    override val knowsNetworks: Boolean get() = reported

    override suspend fun wake(address: MacAddress, network: Ipv4Network): Boolean = withContext(Dispatchers.IO) {
        val all = ipv4Links()
        val link = WakeOnLan.link(network, all.map { it.second })
        val packet = WakeOnLan.packet(address)
        val sent = all.filter { it.second == link }.count { (handle, _) -> send(handle, network, packet) }
        Log.i(TAG, "Sent Wake-on-LAN on $sent networks")
        sent > 0
    }

    override suspend fun networkOf(host: String): Ipv4Network? = withContext(Dispatchers.IO) {
        ipv4Links().firstNotNullOfOrNull { (handle, link) ->
            val addresses = try {
                handle.getAllByName(host).filterIsInstance<Inet4Address>().map(InetAddress::getAddress)
            } catch (_: IOException) {
                emptyList()
            }
            WakeOnLan.networkOf(addresses, listOf(link))
        }
    }

    private fun ipv4Links(): List<Pair<Network, Ipv4Network>> = links.entries.flatMap { (network, properties) ->
        properties.linkAddresses.mapNotNull { link ->
            val ipv4 = link.address as? Inet4Address
            ipv4?.let { Ipv4Network.of(it.address, link.prefixLength) }?.let { network to it }
        }
    }

    // Bound to that network, so that the packet goes out on it whatever the default network is.
    // Without the local network permission the system refuses it.
    private fun send(network: Network, link: Ipv4Network, packet: ByteArray): Boolean = try {
        DatagramSocket().use { socket ->
            network.bindSocket(socket)
            socket.broadcast = true
            val broadcast = InetAddress.getByAddress(link.broadcast)
            socket.send(DatagramPacket(packet, packet.size, broadcast, WakeOnLan.PORT))
        }
        true
    } catch (cause: IOException) {
        Log.w(TAG, "Wake-on-LAN could not be sent (${cause::class.java.simpleName})")
        false
    } catch (cause: SecurityException) {
        Log.w(TAG, "Wake-on-LAN was refused (${cause::class.java.simpleName})")
        false
    }

    private companion object {
        const val TAG = "CueScreen"
    }
}
