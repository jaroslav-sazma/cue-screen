package app.cue.screen.screencore

// Android 17 blocks every connection to the local network without ACCESS_LOCAL_NETWORK, which
// the app asks for just before it connects to a host that is plainly on it: a private, link-local
// or unique local address, or a .local or single-label name. The host alone cannot prove where it
// leads, since a public name may resolve to a local address, so a failure that a missing
// permission explains says so too. Tailscale's addresses, 100.64.0.0/10 and fd7a:115c:a1e0::/48,
// go through its VPN, which the permission does not govern.
object LocalHosts {
    private val ipv4 = Regex("""(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)(\.(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)){3}""")
    private val label = Regex("""[A-Za-z][A-Za-z0-9-]*""")
    private const val MDNS_SUFFIX = ".local"
    private const val TAILSCALE_PREFIX = "fd7a:115c:a1e0:"

    // Whether a missing permission may explain a failure: anything but an address known not to
    // be on the local network, such as loopback, a VPN's or a public one.
    fun mayBeLocal(rawHost: String): Boolean {
        val host = rawHost.trimEnd('.').lowercase()
        val literal = ipv4.matches(host) || ':' in host
        return !literal || looksLocal(host)
    }

    fun looksLocal(rawHost: String): Boolean {
        val host = rawHost.trimEnd('.').lowercase()
        return when {
            ipv4.matches(host) -> ipv4IsLocal(host.split('.').map(String::toInt))
            ':' in host -> ipv6IsLocal(host.substringBefore('%'))
            host.endsWith(MDNS_SUFFIX) -> true
            else -> label.matches(host)
        }
    }

    @Suppress("MagicNumber")
    private fun ipv4IsLocal(octets: List<Int>): Boolean {
        val (a, b) = octets
        return a == 10 || (a == 172 && b in 16..31) || (a == 192 && b == 168) || (a == 169 && b == 254)
    }

    @Suppress("MagicNumber")
    private fun ipv6IsLocal(host: String): Boolean {
        val first = host.substringBefore(':').takeIf { it.isNotEmpty() && !host.startsWith(TAILSCALE_PREFIX) }
            ?.toIntOrNull(16) ?: return false
        val linkLocal = first and 0xffc0 == 0xfe80
        val uniqueLocal = first and 0xfe00 == 0xfc00
        return linkLocal || uniqueLocal
    }
}
