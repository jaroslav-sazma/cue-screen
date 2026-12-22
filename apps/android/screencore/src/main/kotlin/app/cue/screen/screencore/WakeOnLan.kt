package app.cue.screen.screencore

// The hardware address of a Mac's network interface, which Wake-on-LAN wakes it by: six bytes, a
// unicast address, not all zero.
class MacAddress private constructor(private val octets: ByteArray) {

    val bytes: ByteArray get() = octets.copyOf()

    // As macOS shows it, lowercase and apart by colons.
    val text: String get() = octets.joinToString(":") { HEX.format(it.toInt() and BYTE) }

    override fun equals(other: Any?): Boolean = other is MacAddress && other.octets.contentEquals(octets)

    override fun hashCode(): Int = octets.contentHashCode()

    override fun toString(): String = text

    companion object {
        const val SIZE = 6
        private const val HEX = "%02x"
        private const val BYTE = 0xff
        private const val RADIX = 16
        private const val MULTICAST = 0x01

        fun of(bytes: ByteArray): MacAddress? {
            val unicast = bytes.size == SIZE && bytes.any { it != 0.toByte() } && bytes[0].toInt() and MULTICAST == 0
            return if (unicast) MacAddress(bytes.copyOf()) else null
        }

        // Six pairs of hex digits apart by colons or dashes, such as a4:83:e7:01:02:03; a pair may
        // lose its leading zero, as some tools print it.
        fun parse(text: String): MacAddress? {
            val parts = text.trim().split(':', '-')
            val valid = parts.size == SIZE && parts.all { part -> part.length in 1..2 && part.all(::isHexDigit) }
            return if (valid) of(parts.map { it.toInt(RADIX).toByte() }.toByteArray()) else null
        }

        private fun isHexDigit(char: Char): Boolean = char in '0'..'9' || char in 'a'..'f' || char in 'A'..'F'
    }
}

// An IPv4 network as its address masked to a prefix length. One without a broadcast address of its
// own, /31 or /32, is none, and neither is /0.
class Ipv4Network private constructor(private val bits: Int, val prefix: Int) {

    private val mask: Int get() = -1 shl (Int.SIZE_BITS - prefix)

    val address: ByteArray get() = bytesOf(bits)

    val broadcast: ByteArray get() = bytesOf(bits or mask.inv())

    // As a.b.c.d/p.
    val text: String get() = address.joinToString(".") { (it.toInt() and BYTE).toString() } + "/$prefix"

    fun contains(address: ByteArray): Boolean = address.size == SIZE && bitsOf(address) and mask == bits

    override fun equals(other: Any?): Boolean = other is Ipv4Network && other.bits == bits && other.prefix == prefix

    override fun hashCode(): Int = 31 * bits + prefix

    override fun toString(): String = text

    companion object {
        val PREFIXES = 1..30
        private const val SIZE = 4
        private const val BYTE = 0xff
        private const val OCTET_DIGITS = 3

        fun of(address: ByteArray, prefix: Int): Ipv4Network? {
            if (address.size != SIZE || prefix !in PREFIXES) return null
            return Ipv4Network(bitsOf(address) and (-1 shl (Int.SIZE_BITS - prefix)), prefix)
        }

        // Only a network's own address: 192.168.1.0/24, not 192.168.1.7/24.
        fun parse(text: String): Ipv4Network? {
            val parts = text.split('/')
            val octets = parts.first().split('.')
            val valid = parts.size == 2 && parts[1].isDigits(2) && octets.size == SIZE &&
                octets.all { it.isDigits(OCTET_DIGITS) && it.toInt() <= BYTE }
            if (!valid) return null
            val address = octets.map { it.toInt().toByte() }.toByteArray()
            return of(address, parts[1].toInt())?.takeIf { it.address.contentEquals(address) }
        }

        private fun String.isDigits(most: Int): Boolean = length in 1..most && all { it in '0'..'9' }

        private fun bitsOf(address: ByteArray): Int =
            address.fold(0) { bits, byte -> bits shl Byte.SIZE_BITS or (byte.toInt() and BYTE) }

        private fun bytesOf(bits: Int): ByteArray =
            ByteArray(SIZE) { index -> (bits ushr (Byte.SIZE_BITS * (SIZE - 1 - index))).toByte() }
    }
}

object WakeOnLan {
    const val PORT = 9
    private const val SYNC = 6
    private const val REPEATS = 16

    // Six bytes of 0xff, then the hardware address sixteen times.
    fun packet(address: MacAddress): ByteArray {
        val bytes = address.bytes
        return ByteArray(SYNC) { -1 } + ByteArray(REPEATS * bytes.size) { bytes[it % bytes.size] }
    }

    // The packet goes only to the network where the Mac was found: on any other it would name the
    // Mac to strangers and wake nothing.
    fun link(wakeNetwork: Ipv4Network, links: List<Ipv4Network>): Ipv4Network? = links.firstOrNull { it == wakeNetwork }

    // The network of this device that an IPv4 address of the Mac lies in, the one a later wake goes
    // to; none for a Mac reached through a VPN or a router.
    fun networkOf(addresses: List<ByteArray>, links: List<Ipv4Network>): Ipv4Network? =
        links.firstOrNull { link -> addresses.any(link::contains) }
}

// While a Mac wakes, its address does not answer, or its Screen Sharing does not yet: a connection
// that fails so is tried again a moment later, until the Mac has had time to wake. A name that is not
// found stays so, unless it is a Bonjour name (.local), which a sleeping Mac without a sleep proxy
// stops answering for until it wakes.
class WakeRetry(private val startedMillis: Long, host: String) {

    private val nameAnswersOnceAwake = KnownKeys.normalizedHost(host).endsWith(MDNS_SUFFIX)

    var attempts = 1
        private set

    // How long to wait before the next attempt, or null to give up.
    fun retry(end: SessionEnd, nowMillis: Long): Long? {
        val waking = end == SessionEnd.UNREACHABLE || end == SessionEnd.TIMED_OUT ||
            (end == SessionEnd.NOT_FOUND && nameAnswersOnceAwake)
        if (!waking || nowMillis + DELAY_MILLIS >= startedMillis + WINDOW_MILLIS) return null
        attempts++
        return DELAY_MILLIS
    }

    companion object {
        const val WINDOW_MILLIS = 45_000L
        const val DELAY_MILLIS = 3_000L
        private const val MDNS_SUFFIX = ".local"
    }
}
