import Testing

struct KnownServersTests {
    private let key = (0..<32).map { UInt8($0) }
    private let other = [UInt8](repeating: 0xab, count: 32)

    @Test func keepsOneKeyPerHostAndPortAndReadsBackItsText() throws {
        var known = KnownServers()
        known.set(host: "Mac.Local.", port: 5900, key: key)
        known.set(host: "mac.local", port: 5901, key: other)
        known.set(host: "mac.local", port: 5900, key: other)
        #expect(known.key(host: "MAC.local", port: 5900) == other)
        #expect(known.key(host: "mac.local", port: 5902) == nil)
        let read = try KnownServers(text: known.text)
        #expect(read == known)
        let forgotten = known.forget(host: "mac.local.", port: 5901)
        let again = known.forget(host: "mac.local", port: 5901)
        #expect(forgotten && !again)
    }

    @Test func readsWhatScreenctlWrites() throws {
        let text = """
            # The keys of the Macs screenctl logged in to: host, port, key fingerprint.
            mac.local 5900 SHA256:\(String(repeating: "ab", count: 32))

            """
        let known = try KnownServers(text: text)
        #expect(known.key(host: "mac.local", port: 5900) == other)
    }

    @Test func aDamagedLineSpoilsTheFile() {
        #expect(throws: KnownServers.ReadError.damagedLine(2)) {
            try KnownServers(text: "# header\nmac.local 5900 not-a-key\n")
        }
        #expect(throws: KnownServers.ReadError.damagedLine(1)) {
            try KnownServers(text: "mac.local 99999 SHA256:\(String(repeating: "00", count: 32))")
        }
    }

    @Test func fingerprintsRoundTrip() {
        let text = KnownServers.fingerprint(key)
        #expect(text.hasPrefix("SHA256:000102"))
        #expect(KnownServers.key(fromFingerprint: text) == key)
        #expect(KnownServers.key(fromFingerprint: "SHA256:zz") == nil)
        #expect(
            KnownServers.key(fromFingerprint: "SHA256:" + String(repeating: "+f", count: 32)) == nil
        )
        #expect(KnownServers.normalized("Mac.Local.") == "mac.local")
        #expect(
            KnownServers.normalized("ÉMAC") == "Émac", "only ASCII is folded, as screenctl does")
        #expect(KnownServers.key(fromFingerprint: String(text.dropFirst(7))) == nil)
    }

    @Test(arguments: ["", "#mac", "mac local", "mac\nother", "mac\t"])
    func refusesHostsThatDoNotFitOneField(host: String) {
        #expect(!KnownServers.isValidHost(host))
    }
}
