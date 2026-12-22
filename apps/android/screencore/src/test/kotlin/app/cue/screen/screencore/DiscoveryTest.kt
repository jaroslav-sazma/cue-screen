package app.cue.screen.screencore

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Test

class DiscoveryTest {

    @Test
    fun `a Mac found is reached by its Bonjour host name, which Android hands out without local`() {
        val found = Discovery.mac("Studio", "Studio-2", listOf("192.168.1.9", "fe80::1%wlan0"), 5900)

        assertEquals(DiscoveredMac("Studio", "Studio-2.local", 5900), found)
        assertEquals("Studio-2.local", Discovery.mac("Studio", "Studio-2.local.", emptyList(), 5900)?.host)
    }

    @Test
    fun `without a host name, an IPv4 address, then an IPv6 one that needs no interface`() {
        assertEquals("192.168.1.9", Discovery.mac("Studio", null, listOf("fd00::9", "192.168.1.9"), 5900)?.host)
        assertEquals("fd00::9", Discovery.mac("Studio", "", listOf("fe80::1%wlan0", "fe80::2", "fd00::9"), 5900)?.host)
        assertEquals("192.168.1.9", Discovery.mac("Studio", "a.b", listOf("192.168.1.9"), 5900)?.host)
    }

    @Test
    fun `a Mac that reported nothing to reach it by is none`() {
        assertNull(Discovery.mac("Studio", null, listOf("fe80::1%wlan0"), 5900))
        assertNull(Discovery.mac("Studio", null, emptyList(), 5900))
    }

    @Test
    fun `the port is kept, and one that cannot be is the default`() {
        assertEquals(5901, Discovery.mac("Studio", "Studio", emptyList(), 5901)?.port)
        assertEquals(5900, Discovery.mac("Studio", "Studio", emptyList(), 0)?.port)
        assertEquals(5900, Discovery.mac("Studio", "Studio", emptyList(), 70_000)?.port)
    }

    @Test
    fun `a Bonjour name is a label of at most 63 bytes`() {
        assertEquals("Alice’s Mac", Discovery.bonjourName(" Alice’s Mac "))
        assertNull(Discovery.bonjourName("ž".repeat(32)))
        assertEquals("ž".repeat(31), Discovery.bonjourName("ž".repeat(31)))
        assertNull(Discovery.bonjourName("tab\there"))
        assertNull(Discovery.bonjourName("  "))
        assertNull(Discovery.mac("ž".repeat(40), "Studio", emptyList(), 5900)?.bonjourName)
    }
}
