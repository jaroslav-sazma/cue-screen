import Foundation

// An IPv4 address of this Mac: the interface it is on, its network and its broadcast address.
nonisolated struct LocalInterface: Equatable, Sendable {
    let index: Int
    let address: [UInt8]
    let network: IPv4Network
    let broadcast: [UInt8]?
}

nonisolated enum WakeOnLAN {
    static let port: UInt16 = 9

    // Six bytes of 0xff, then the hardware address sixteen times.
    static func packet(for address: MACAddress) -> [UInt8] {
        [UInt8](repeating: 0xff, count: 6) + (0..<16).flatMap { _ in address.bytes }
    }

    // The interfaces of this Mac on the network where the Mac's hardware address was learned,
    // whose broadcast address the packet goes to; on any other network it would name the Mac to
    // strangers and wake nothing.
    static func interfaces(on network: IPv4Network, among interfaces: [LocalInterface])
        -> [LocalInterface]
    {
        interfaces.filter { $0.network == network && $0.broadcast != nil }
    }

    // The network of the interface the Mac's neighbour entry is on. An IPv4 address of the Mac
    // must lie in it, so that an entry on another interface, or a route through a router, is
    // not taken for the Mac's link; a Mac reached by IPv6 alone takes the interface's network.
    static func network(
        of entry: NeighborTable.Entry, macAddresses: [[UInt8]], among interfaces: [LocalInterface]
    ) -> IPv4Network? {
        let candidates = interfaces.filter { $0.index == entry.interface && $0.broadcast != nil }
        let ipv4 = macAddresses.filter { $0.count == 4 }
        if ipv4.isEmpty {
            return candidates.first?.network
        }
        return candidates.first { candidate in ipv4.contains { candidate.network.contains($0) } }?
            .network
    }
}

// While a Mac wakes, its address does not answer, or its Screen Sharing does not yet: a
// connection that fails so is tried again, a moment later, until the Mac has had time to wake. A
// name that is not found stays so, unless it is a Bonjour name (.local), which a sleeping Mac
// without a sleep proxy stops answering for until it wakes.
nonisolated struct WakeRetry: Equatable, Sendable {
    static let window: TimeInterval = 45
    static let delay: TimeInterval = 3

    let started: TimeInterval
    let nameAnswersOnceAwake: Bool
    private(set) var attempts = 1

    init(started: TimeInterval, host: String) {
        self.started = started
        nameAnswersOnceAwake = KnownServers.normalized(host).hasSuffix(".local")
    }

    // How long to wait before the next attempt, or nil to give up.
    mutating func retry(after end: SessionEnd, at now: TimeInterval) -> TimeInterval? {
        let waking =
            end == .unreachable || end == .timedOut || (end == .notFound && nameAnswersOnceAwake)
        guard waking, now + Self.delay < started + Self.window else { return nil }
        attempts += 1
        return Self.delay
    }
}
