import Testing

struct ConnectRequestTests {
    private func make(
        _ host: String, _ user: String = "alice", kind: SessionKind = .own, password: Int = 8
    ) -> Result<ConnectRequest, ConnectRequest.Problem> {
        ConnectRequest.make(host: host, user: user, kind: kind, passwordBytes: password)
    }

    @Test func takesTheDefaultPortOrTheOneAfterTheHost() throws {
        let plain = try make(" mac.local ", " alice ").get()
        #expect(plain == ConnectRequest(host: "mac.local", port: 5900, user: "alice"))
        let ported = try make("mac.local:5901").get()
        #expect(ported.port == 5901)
        let v6 = try make("[fe80::1%en0]:5902").get()
        #expect(v6 == ConnectRequest(host: "fe80::1%en0", port: 5902, user: "alice"))
        let bare = try make("fe80::1").get()
        #expect(bare == ConnectRequest(host: "fe80::1", port: 5900, user: "alice"))
    }

    @Test(arguments: [
        ("mac.local", 5900), ("mac.local", 5901), ("192.0.2.7", 5901), ("fe80::1", 5900),
        ("fe80::1", 5901), ("fe80::1%en0", 5902),
    ])
    func writesAnAddressItReadsBack(host: String, port: UInt16) throws {
        let request = try make(ConnectRequest.address(host: host, port: port)).get()
        #expect(request == ConnectRequest(host: host, port: port, user: "alice"))
    }

    @Test func namesWhatIsMissingOrWrong() {
        #expect(make(" ") == .failure(.noHost))
        #expect(make("mac.local", "") == .failure(.noUser))
        #expect(make("mac.local:0") == .failure(.invalidPort))
        #expect(make("mac.local:x") == .failure(.invalidPort))
        #expect(make("[::1]x") == .failure(.invalidPort))
        #expect(make("#mac") == .failure(.invalidHost))
    }

    @Test func keepsToTheProtocolsLimitsInBytes() {
        let longest = String(repeating: "a", count: 234)
        #expect((try? make("mac.local", longest, kind: .console).get()) != nil)
        #expect(make("mac.local", longest + "a", kind: .console) == .failure(.userTooLong))
        let accented = String(repeating: "é", count: 32)
        #expect(make("mac.local", accented) == .failure(.userTooLongForOwnSession))
        #expect((try? make("mac.local", String(accented.dropFirst())).get()) != nil)
        #expect(make("mac.local", password: 64) == .failure(.passwordTooLongForOwnSession))
        #expect((try? make("mac.local", kind: .console, password: 64).get()) != nil)
        #expect((try? make("mac.local", password: 63).get()) != nil)
    }
}
