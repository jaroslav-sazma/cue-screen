import Darwin
import Testing

struct NeighborTableTests {
    private static let mac: [UInt8] = [0xa4, 0x83, 0xe7, 0x01, 0x02, 0x03]

    // A routing message as sysctl writes it: the header, little-endian, and its addresses each
    // padded to four bytes.
    private static func message(_ addresses: [[UInt8]], flags: Int32 = RTA_DST | RTA_GATEWAY)
        -> [UInt8]
    {
        let padded = addresses.flatMap { $0 + [UInt8](repeating: 0, count: (4 - $0.count % 4) % 4) }
        var header = [UInt8](repeating: 0, count: NeighborTable.headerLength)
        let length = header.count + padded.count
        header[0] = UInt8(length & 0xff)
        header[1] = UInt8(length >> 8)
        withUnsafeBytes(of: flags.littleEndian) { header.replaceSubrange(12..<16, with: $0) }
        return header + padded
    }

    private static func inet(_ address: [UInt8]) -> [UInt8] {
        [16, UInt8(AF_INET), 0, 0] + address + [UInt8](repeating: 0, count: 8)
    }

    private static func inet6(_ address: [UInt8]) -> [UInt8] {
        [28, UInt8(AF_INET6), 0, 0, 0, 0, 0, 0] + address + [0, 0, 0, 0]
    }

    // sockaddr_dl with the interface's name before the address, as en0 has it.
    private static func link(_ address: [UInt8]) -> [UInt8] {
        let name = Array("en0".utf8)
        let body: [UInt8] = [UInt8(AF_LINK), 4, 0, 6, UInt8(name.count), UInt8(address.count), 0]
        let bytes = body + name + address
        return [UInt8(max(20, bytes.count + 1))] + bytes
            + [UInt8](repeating: 0, count: max(0, 19 - bytes.count))
    }

    @Test func findsTheHardwareAddressOfAnIPv4Neighbour() {
        let dump =
            Self.message([Self.inet([192, 0, 2, 1]), Self.link([2, 0, 0, 0, 0, 1])])
            + Self.message([Self.inet([192, 0, 2, 7]), Self.link(Self.mac)])
        let entries = NeighborTable.parse(dump)
        #expect(entries.count == 2)
        let entry = NeighborTable.entry(of: [[192, 0, 2, 7]], in: entries)
        #expect(entry?.hardware.bytes == Self.mac)
        #expect(entry?.interface == 4)
        #expect(NeighborTable.entry(of: [[192, 0, 2, 9]], in: entries) == nil)
    }

    @Test func aLinkLocalIPv6NeighbourMatchesWithoutItsKernelScope() {
        var kernel: [UInt8] = [0xfe, 0x80, 0, 4] + [UInt8](repeating: 0, count: 4)
        kernel += [0xa6, 0x83, 0xe7, 0xff, 0xfe, 0x01, 0x02, 0x03]
        var wanted = kernel
        wanted[3] = 0
        let dump = Self.message([Self.inet6(kernel), Self.link(Self.mac)])
        let entries = NeighborTable.parse(dump)
        #expect(NeighborTable.entry(of: [wanted], in: entries)?.hardware.bytes == Self.mac)
    }

    @Test func incompleteAndForeignEntriesAreSkipped() {
        let incomplete = Self.message([Self.inet([192, 0, 2, 7]), Self.link([])])
        let noGateway = Self.message([Self.inet([192, 0, 2, 8])], flags: RTA_DST)
        let broadcast = Self.message([
            Self.inet([192, 0, 2, 255]), Self.link([0xff, 0xff, 0xff, 0xff, 0xff, 0xff]),
        ])
        #expect(NeighborTable.parse(incomplete + noGateway + broadcast).isEmpty)
    }

    @Test func aTruncatedDumpStopsAtTheLastWholeMessage() {
        let whole = Self.message([Self.inet([192, 0, 2, 7]), Self.link(Self.mac)])
        let dump = whole + whole.prefix(whole.count - 1)
        #expect(NeighborTable.parse(dump).count == 1)
        #expect(NeighborTable.parse([]).isEmpty)
        #expect(NeighborTable.parse([0, 0, 0, 0]).isEmpty)
    }
}

struct WakeTests {
    @Test func theMagicPacketRepeatsTheAddressSixteenTimesAfterSixFFs() throws {
        let address = try #require(MACAddress(string: "a4:83:e7:01:02:03"))
        let packet = WakeOnLAN.packet(for: address)
        #expect(packet.count == 102)
        #expect(packet.prefix(6).allSatisfy { $0 == 0xff })
        for copy in 0..<16 {
            #expect(Array(packet[6 + copy * 6..<12 + copy * 6]) == address.bytes)
        }
    }

    @Test func aMacThatDoesNotAnswerIsTriedAgainWhileItMayBeWaking() {
        var retry = WakeRetry(started: 100, host: "192.0.2.7")
        #expect(retry.retry(after: .unreachable, at: 101) == WakeRetry.delay)
        #expect(retry.retry(after: .timedOut, at: 115) == WakeRetry.delay)
        #expect(retry.attempts == 3)
        #expect(retry.retry(after: .wrongCredentials, at: 120) == nil)
        #expect(retry.retry(after: .declined, at: 120) == nil)
        #expect(retry.retry(after: .unreachable, at: 100 + WakeRetry.window - 1) == nil)
    }

    @Test func aNameNotFoundIsTriedAgainOnlyWhenItIsABonjourName() {
        var dns = WakeRetry(started: 100, host: "mac.example.com")
        let afterDNS = dns.retry(after: .notFound, at: 101)
        #expect(afterDNS == nil)
        var bonjour = WakeRetry(started: 100, host: "Mac-mini.LOCAL.")
        let afterBonjour = bonjour.retry(after: .notFound, at: 101)
        #expect(afterBonjour == WakeRetry.delay)
    }

    private static let home = IPv4Network(string: "192.168.1.0/24")!

    private static func interface(_ index: Int, _ address: [UInt8], prefix: Int = 24)
        -> LocalInterface
    {
        let network = IPv4Network(address: address, prefix: prefix)!
        return LocalInterface(
            index: index, address: address, network: network,
            broadcast: [address[0], address[1], address[2], 255])
    }

    @Test func wakeOnLANGoesOnlyToTheNetworkWhereTheAddressWasLearned() {
        let wifi = Self.interface(4, [192, 168, 1, 20])
        let cafe = Self.interface(5, [10, 0, 0, 20])
        let tunnel = LocalInterface(
            index: 6, address: [192, 168, 1, 21], network: Self.home, broadcast: nil)
        #expect(WakeOnLAN.interfaces(on: Self.home, among: [wifi, cafe, tunnel]) == [wifi])
        #expect(WakeOnLAN.interfaces(on: Self.home, among: [cafe, tunnel]).isEmpty)
    }

    @Test func theNetworkIsThatOfTheNeighboursInterfaceWithTheMacInIt() throws {
        let wifi = Self.interface(4, [192, 168, 1, 20])
        let ethernet = Self.interface(7, [10, 0, 0, 20])
        let hardware = try #require(MACAddress(string: "a4:83:e7:01:02:03"))
        let entry = NeighborTable.Entry(
            address: [192, 168, 1, 7], hardware: hardware, interface: 4)
        let interfaces = [ethernet, wifi]
        #expect(
            WakeOnLAN.network(of: entry, macAddresses: [[192, 168, 1, 7]], among: interfaces)
                == Self.home)
        #expect(
            WakeOnLAN.network(of: entry, macAddresses: [[10, 0, 0, 7]], among: interfaces) == nil,
            "the Mac's address is not on that interface's network")
        let linkLocal: [UInt8] = [0xfe, 0x80] + [UInt8](repeating: 0, count: 13) + [7]
        #expect(
            WakeOnLAN.network(of: entry, macAddresses: [linkLocal], among: interfaces)
                == Self.home)
        let elsewhere = NeighborTable.Entry(
            address: [192, 168, 1, 7], hardware: hardware, interface: 9)
        #expect(
            WakeOnLAN.network(of: elsewhere, macAddresses: [[192, 168, 1, 7]], among: interfaces)
                == nil)
    }
}

struct ScreenLockTests {
    @Test func theLockShortcutReleasesEverythingItPresses() {
        let presses = ScreenLock.keys.filter(\.down).map(\.keysym)
        let releases = ScreenLock.keys.filter { !$0.down }.map(\.keysym)
        #expect(presses == [Keysym.controlLeft, Keysym.commandLeft, ScreenLock.q])
        #expect(releases == presses.reversed())
    }
}
