package app.cue.screen.screencore

import org.junit.jupiter.api.Assertions.assertArrayEquals
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.params.ParameterizedTest
import org.junit.jupiter.params.provider.ValueSource

class WakeOnLanTest {

    @Test
    fun `a hardware address reads with colons or dashes and shows as macOS shows it`() {
        assertEquals("a4:83:e7:01:02:03", MacAddress.parse("A4:83:E7:01:02:03")?.text)
        assertEquals("a4:83:e7:01:02:03", MacAddress.parse(" a4-83-e7-1-2-3 ")?.text)
        assertEquals(MacAddress.parse("a4:83:e7:01:02:03"), MacAddress.parse("a4-83-e7-01-02-03"))
    }

    @ParameterizedTest
    @ValueSource(
        strings = [
            "", "a4:83:e7:01:02", "a4:83:e7:01:02:03:04", "a4:83:e7:01:02:g3", "a4:83:e7:01:02:003",
            "a4:83:e7::02:03", "00:00:00:00:00:00", "01:00:5e:00:00:fb", "ff:ff:ff:ff:ff:ff", "a483e7010203",
        ],
    )
    fun `what is not a unicast hardware address is refused`(text: String) {
        assertNull(MacAddress.parse(text), text)
    }

    @Test
    fun `the magic packet is six bytes of 0xff and the address sixteen times`() {
        val address = checkNotNull(MacAddress.parse("a4:83:e7:01:02:03"))
        val packet = WakeOnLan.packet(address)

        assertEquals(102, packet.size)
        assertArrayEquals(ByteArray(6) { -1 }, packet.copyOfRange(0, 6))
        (0 until 16).forEach { copy ->
            assertArrayEquals(address.bytes, packet.copyOfRange(6 + copy * 6, 12 + copy * 6), "copy $copy")
        }
    }

    @Test
    fun `a network has its own address, its prefix and its broadcast address`() {
        val network = checkNotNull(Ipv4Network.of(bytes(192, 168, 1, 37), 24))

        assertEquals("192.168.1.0/24", network.text)
        assertArrayEquals(bytes(192, 168, 1, 255), network.broadcast)
        assertTrue(network.contains(bytes(192, 168, 1, 200)))
        assertFalse(network.contains(bytes(192, 168, 2, 1)))
        assertFalse(network.contains(ByteArray(16)))
        assertEquals("10.0.0.0/8", Ipv4Network.of(bytes(10, 1, 2, 3), 8)?.text)
        assertArrayEquals(bytes(172, 16, 7, 255), Ipv4Network.of(bytes(172, 16, 4, 9), 22)?.broadcast)
    }

    @Test
    fun `a network reads back from its text, and only from its own address`() {
        assertEquals(Ipv4Network.of(bytes(192, 168, 1, 0), 24), Ipv4Network.parse("192.168.1.0/24"))
        listOf(
            "192.168.1.7/24", "192.168.1.0", "192.168.1.0/", "192.168.1.0/31", "0.0.0.0/0", "192.168.1/24",
            "192.168.1.256/24", "192.168.01.0/24x", "a.b.c.d/24", "192.168.1.0/-8", "1.2.3.4/32",
        ).forEach { assertNull(Ipv4Network.parse(it), it) }
    }

    @Test
    fun `a network without a broadcast address of its own is none`() {
        assertNull(Ipv4Network.of(bytes(10, 0, 0, 1), 31))
        assertNull(Ipv4Network.of(bytes(10, 0, 0, 1), 32))
        assertNull(Ipv4Network.of(bytes(10, 0, 0, 1), 0))
        assertNull(Ipv4Network.of(ByteArray(16), 64))
    }

    @Test
    fun `the packet goes only to the network the Mac was found on`() {
        val home = checkNotNull(Ipv4Network.parse("192.168.1.0/24"))
        val office = checkNotNull(Ipv4Network.parse("10.20.0.0/16"))

        assertEquals(home, WakeOnLan.link(home, listOf(office, home)))
        assertNull(WakeOnLan.link(home, listOf(office)))
        assertNull(WakeOnLan.link(home, listOf(checkNotNull(Ipv4Network.parse("192.168.0.0/16")))))
    }

    @Test
    fun `the network learned is the one an IPv4 address of the Mac lies in`() {
        val home = checkNotNull(Ipv4Network.parse("192.168.1.0/24"))
        val other = checkNotNull(Ipv4Network.parse("10.20.0.0/16"))

        val mac = listOf(bytes(100, 101, 102, 103), bytes(192, 168, 1, 9))

        assertEquals(home, WakeOnLan.networkOf(mac, listOf(other, home)))
        assertNull(WakeOnLan.networkOf(listOf(bytes(100, 101, 102, 103)), listOf(other, home)), "through a VPN")
        assertNull(WakeOnLan.networkOf(emptyList(), listOf(home)))
    }

    @Test
    fun `a Mac that does not answer is tried again every 3 s for 45 s`() {
        val retry = WakeRetry(startedMillis = 1_000, host = "192.168.1.9")

        assertEquals(3_000L, retry.retry(SessionEnd.UNREACHABLE, nowMillis = 11_000))
        assertEquals(3_000L, retry.retry(SessionEnd.TIMED_OUT, nowMillis = 42_999))
        assertEquals(3, retry.attempts)
        assertNull(retry.retry(SessionEnd.TIMED_OUT, nowMillis = 43_000), "the next try would come after 45 s")
    }

    @Test
    fun `an end that waking does not explain is not tried again`() {
        val retry = WakeRetry(startedMillis = 0, host = "mac.example.com")

        listOf(SessionEnd.NOT_FOUND, SessionEnd.WRONG_CREDENTIALS, SessionEnd.DISCONNECTED, SessionEnd.KEY_CHANGED)
            .forEach { assertNull(retry.retry(it, nowMillis = 1_000), it.name) }
        assertEquals(1, retry.attempts)
    }

    @Test
    fun `a Bonjour name that is not found yet is tried again`() {
        assertEquals(3_000L, WakeRetry(startedMillis = 0, host = "Mac.LOCAL.").retry(SessionEnd.NOT_FOUND, 1_000))
    }

    private fun bytes(vararg values: Int): ByteArray = values.map { it.toByte() }.toByteArray()
}
