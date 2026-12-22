package app.cue.screen.screencore

import org.junit.jupiter.params.ParameterizedTest
import org.junit.jupiter.params.provider.ValueSource
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue

class LocalHostsTest {

    @ParameterizedTest
    @ValueSource(
        strings = [
            "192.168.1.20", "10.20.30.40", "172.16.0.1", "172.31.255.255", "169.254.3.4", "mac.local",
            "Mac.local.", "studio", "fe80::1%wlan0", "fd12:3456::1",
        ],
    )
    fun `a host plainly on the local network asks for the permission`(host: String) {
        assertTrue(LocalHosts.looksLocal(host), host)
    }

    @ParameterizedTest
    @ValueSource(
        strings = [
            "100.101.102.103", "fd7a:115c:a1e0::1", "mac.tailnet.ts.net", "example.com", "8.8.8.8",
            "172.32.0.1", "010.010.010.010", "127.0.0.1", "::1", "2001:db8::1",
        ],
    )
    fun `a public, VPN or loopback host does not`(host: String) {
        assertFalse(LocalHosts.looksLocal(host), host)
    }

    @ParameterizedTest
    @ValueSource(strings = ["mac.example.com", "mac.local", "192.168.1.20", "fe80::1"])
    fun `a failure may be the permission's for a name or a local address`(host: String) {
        assertTrue(LocalHosts.mayBeLocal(host), host)
    }

    @ParameterizedTest
    @ValueSource(strings = ["127.0.0.1", "::1", "100.101.102.103", "8.8.8.8", "fd7a:115c:a1e0::1"])
    fun `not for an address known to be elsewhere`(host: String) {
        assertFalse(LocalHosts.mayBeLocal(host), host)
    }
}
