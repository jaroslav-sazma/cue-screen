package app.cue.screen.screencore

// A Mac that the system's picker found offering Screen Sharing on the local network, as a new
// favourite takes it: the name it advertises, and where to reach it.
data class DiscoveredMac(val bonjourName: String?, val host: String, val port: Int)

object Discovery {
    const val SERVICE_TYPE = "_rfb._tcp"
    const val MAX_BONJOUR_BYTES = 63
    private const val MDNS_SUFFIX = ".local"
    private const val LINK_LOCAL = "fe80:"

    // The resolved host name first, as the macOS app takes it, since a Mac's address may change and
    // its name does not; Android hands it out without ".local", which goes back on. Without a name,
    // an IPv4 address, or an IPv6 one that needs no interface to be reached. Null when the Mac
    // cannot be reached by anything it reported.
    fun mac(serviceName: String?, hostname: String?, addresses: List<String>, port: Int): DiscoveredMac? {
        val name = hostname?.trim()?.trimEnd('.')?.removeSuffix(MDNS_SUFFIX)
            ?.takeIf { it.isNotEmpty() && '.' !in it }?.plus(MDNS_SUFFIX)
        val ipv4 = addresses.filter { ':' !in it }
        val ipv6 = addresses.filter { ':' in it && '%' !in it && !it.lowercase().startsWith(LINK_LOCAL) }
        val host = (listOfNotNull(name) + ipv4 + ipv6).firstOrNull(::reachable) ?: return null
        val known = port.takeIf { it in 1..ConnectRequest.MAX_PORT } ?: ConnectRequest.DEFAULT_PORT
        return DiscoveredMac(bonjourName(serviceName), host, known)
    }

    fun bonjourName(name: String?): String? =
        name?.trim()?.takeIf { it.isNotEmpty() && it.utf8Size() <= MAX_BONJOUR_BYTES && it.none(Char::isISOControl) }

    private fun reachable(host: String): Boolean =
        ConnectRequest.isValidHost(host) && host.utf8Size() <= ConnectRequest.MAX_HOST_BYTES
}
