package app.cue.screen.session

import app.cue.screen.screencore.Ipv4Network
import app.cue.screen.screencore.MacAddress

// This device's own networks, for Wake-on-LAN. Both calls go to the network and run off the main
// thread; without the local network permission neither does anything.
interface LocalLink {

    // The magic packet for `address`, broadcast on the network of this device that is `network`,
    // and on no other. Whether it went.
    suspend fun wake(address: MacAddress, network: Ipv4Network): Boolean

    // The network of this device that an IPv4 address of `host` lies in: the Mac's link, which a
    // later wake goes to. None for a Mac reached through a VPN or beyond a router.
    suspend fun networkOf(host: String): Ipv4Network?

    // Whether the system has reported a Wi-Fi or Ethernet network of this device since the app
    // came to the front. It reports them a moment after it is asked, and not at all where there is
    // none, so before that nothing tells the one from the other.
    val knowsNetworks: Boolean

    object None : LocalLink {
        override val knowsNetworks: Boolean = true

        override suspend fun wake(address: MacAddress, network: Ipv4Network): Boolean = false

        override suspend fun networkOf(host: String): Ipv4Network? = null
    }
}
