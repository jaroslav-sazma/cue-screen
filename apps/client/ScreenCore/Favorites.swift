import CoreGraphics
import Foundation

// Which of the Mac's displays an account's session shows: automatically by the local monitors,
// or only one of them.
nonisolated enum DisplayChoice: String, Sendable {
    case automatic
    case main
    case second
}

nonisolated struct MACAddress: Hashable, Sendable {
    let bytes: [UInt8]

    // A unicast address of a network interface: not empty, not broadcast, not multicast.
    init?(bytes: [UInt8]) {
        guard bytes.count == 6, bytes.contains(where: { $0 != 0 }), bytes[0] & 1 == 0 else {
            return nil
        }
        self.bytes = bytes
    }

    // Six pairs of hex digits, apart by colons or dashes.
    init?(string: String) {
        let parts = string.trimmingCharacters(in: .whitespaces).split(
            omittingEmptySubsequences: false, whereSeparator: { $0 == ":" || $0 == "-" })
        guard parts.count == 6 else { return nil }
        var bytes: [UInt8] = []
        for part in parts {
            guard (1...2).contains(part.count), part.allSatisfy(\.isHexDigit),
                let byte = UInt8(part, radix: 16)
            else { return nil }
            bytes.append(byte)
        }
        self.init(bytes: bytes)
    }

    var string: String {
        bytes.map { String(format: "%02x", $0) }.joined(separator: ":")
    }
}

// An IPv4 network as an address and a prefix length, the address masked to it. One that has no
// broadcast address of its own, /31 or /32, is none.
nonisolated struct IPv4Network: Hashable, Sendable {
    static let prefixes = 1...30

    let address: [UInt8]
    let prefix: Int

    init?(address: [UInt8], prefix: Int) {
        guard address.count == 4, Self.prefixes.contains(prefix) else { return nil }
        self.prefix = prefix
        self.address = Self.masked(address, prefix: prefix)
    }

    init?(address: [UInt8], netmask: [UInt8]) {
        guard let prefix = Self.prefix(ofNetmask: netmask) else { return nil }
        self.init(address: address, prefix: prefix)
    }

    // As a.b.c.d/p.
    init?(string: String) {
        let parts = string.split(separator: "/", omittingEmptySubsequences: false)
        guard parts.count == 2, let prefix = Int(parts[1]), parts[1].allSatisfy(Self.isDigit)
        else { return nil }
        let octets = parts[0].split(separator: ".", omittingEmptySubsequences: false)
        guard octets.count == 4 else { return nil }
        var address: [UInt8] = []
        for octet in octets {
            guard (1...3).contains(octet.count), octet.allSatisfy(Self.isDigit),
                let value = UInt8(octet)
            else { return nil }
            address.append(value)
        }
        guard Self.masked(address, prefix: prefix) == address else { return nil }
        self.init(address: address, prefix: prefix)
    }

    var string: String {
        address.map(String.init).joined(separator: ".") + "/\(prefix)"
    }

    func contains(_ address: [UInt8]) -> Bool {
        address.count == 4 && Self.masked(address, prefix: prefix) == self.address
    }

    private static func isDigit(_ character: Character) -> Bool {
        ("0"..."9").contains(character)
    }

    private static func masked(_ address: [UInt8], prefix: Int) -> [UInt8] {
        address.enumerated().map { index, byte in
            let bits = min(max(prefix - index * 8, 0), 8)
            return byte & UInt8(truncatingIfNeeded: 0xff << (8 - bits))
        }
    }

    private static func prefix(ofNetmask netmask: [UInt8]) -> Int? {
        guard netmask.count == 4 else { return nil }
        let value = netmask.reduce(UInt32(0)) { $0 << 8 | UInt32($1) }
        let prefix = (~value).leadingZeroBitCount
        guard value == (prefix == 0 ? 0 : UInt32.max << (32 - prefix)) else { return nil }
        return prefix
    }
}

// Where a window of a session was last left outside full screen, in screen coordinates.
nonisolated struct SavedFrame: Equatable, Sendable {
    let frame: CGRect
}

nonisolated enum WindowRole: String, Sendable {
    case main
    case second
}

nonisolated struct FavoriteAccount: Identifiable, Equatable, Sendable {
    let id: UUID
    var user: String
    var kind: SessionKind = .own
    var quality: QualityChoice = .adaptive
    var display: DisplayChoice = .automatic
    var locksOnDisconnect = false
    var frames: [WindowRole: SavedFrame] = [:]

    // Only a session of the account's own is locked: the console's screen belongs to the person
    // at the Mac.
    var locksScreen: Bool { kind == .own && locksOnDisconnect }
}

nonisolated struct FavoriteMac: Identifiable, Equatable, Sendable {
    let id: UUID
    var name: String
    var host: String
    var port: UInt16 = ConnectRequest.defaultPort
    // The instance name the Mac advertises over Bonjour, which wakes it through a sleep proxy.
    var bonjourName: String?
    // Learned from the neighbour table after a connection on the local link, or typed, for
    // Wake-on-LAN, which goes only to the IPv4 network it was learned or last found on.
    var macAddress: MACAddress?
    var wakeNetwork: IPv4Network?
    // SHA-256 of the Mac's key, trusted on first use.
    var pinnedKey: [UInt8]?
    var accounts: [FavoriteAccount] = []

    var title: String { name.isEmpty ? ConnectRequest.address(host: host, port: port) : name }

    func isAt(host: String, port: UInt16) -> Bool {
        KnownServers.normalized(self.host) == KnownServers.normalized(host) && self.port == port
    }

    func passwordKey(for account: FavoriteAccount) -> PasswordKey {
        PasswordKey(account: account.id, host: host, port: port, user: account.user)
    }
}

// The favourite Macs and their accounts, and what each change means for the passwords in the
// Keychain: a password goes with its account, or when the account's Mac, host, port or user
// changes, which the caller moves it across first.
nonisolated struct FavoritesLibrary: Equatable, Sendable {
    static let maxMacs = 256
    static let maxAccounts = 32

    private(set) var macs: [FavoriteMac] = []

    init(macs: [FavoriteMac] = []) {
        self.macs = macs
    }

    func mac(_ id: UUID) -> FavoriteMac? {
        macs.first { $0.id == id }
    }

    func mac(ofAccount id: UUID) -> FavoriteMac? {
        macs.first { $0.accounts.contains { $0.id == id } }
    }

    func account(_ id: UUID) -> FavoriteAccount? {
        mac(ofAccount: id)?.accounts.first { $0.id == id }
    }

    var passwordKeys: Set<PasswordKey> {
        Set(macs.flatMap { mac in mac.accounts.map(mac.passwordKey) })
    }

    // Adds or replaces a Mac. A Mac at another address may be another Mac: its pinned key, the
    // network of its hardware address and that address, unless the same change gives another
    // one, no longer apply. A Mac new to the list, or given another address,
    // takes the key `pinned` gives for its address, which screenctl may have pinned; a key the
    // user forgot does not come back so. Returns the passwords no account uses any more.
    @discardableResult
    mutating func save(
        _ mac: FavoriteMac, pinned: (String, UInt16) -> [UInt8]? = { _, _ in nil }
    ) -> Set<PasswordKey> {
        let before = passwordKeys
        var mac = mac
        if let index = macs.firstIndex(where: { $0.id == mac.id }) {
            let old = macs[index]
            if !old.isAt(host: mac.host, port: mac.port) {
                mac.pinnedKey = pinned(mac.host, mac.port)
                if mac.macAddress == old.macAddress {
                    mac.macAddress = nil
                }
                mac.wakeNetwork = nil
            }
            macs[index] = mac
        } else {
            guard macs.count < Self.maxMacs else { return [] }
            if mac.pinnedKey == nil {
                mac.pinnedKey = pinned(mac.host, mac.port)
            }
            macs.append(mac)
        }
        return before.subtracting(passwordKeys)
    }

    @discardableResult
    mutating func remove(_ id: UUID) -> Set<PasswordKey> {
        let before = passwordKeys
        macs.removeAll { $0.id == id }
        return before.subtracting(passwordKeys)
    }

    mutating func forgetKey(of id: UUID) {
        update(id) { $0.pinnedKey = nil }
    }

    // What a session learned about the Mac it reached at `host` and `port` applies only while
    // the Mac is still there: one the user gave another address meanwhile may be another Mac.
    // Returns whether the key changed.
    @discardableResult
    mutating func pin(_ key: [UInt8], for id: UUID, reachedAt host: String, port: UInt16) -> Bool {
        guard let mac = mac(id), mac.isAt(host: host, port: port), mac.pinnedKey != key else {
            return false
        }
        update(id) { $0.pinnedKey = key }
        return true
    }

    // A hardware address the user typed, or learned before, stays, and takes the network it was
    // found on; clearing it learns it again. Returns whether anything changed.
    @discardableResult
    mutating func learn(
        _ address: MACAddress, on network: IPv4Network, for id: UUID, reachedAt host: String,
        port: UInt16
    ) -> Bool {
        guard let mac = mac(id), mac.isAt(host: host, port: port),
            mac.macAddress == nil || mac.macAddress == address,
            mac.macAddress != address || mac.wakeNetwork != network
        else { return false }
        update(id) {
            $0.macAddress = address
            $0.wakeNetwork = network
        }
        return true
    }

    mutating func remember(_ frame: SavedFrame, role: WindowRole, ofAccount id: UUID) {
        updateAccount(id) { $0.frames[role] = frame }
    }

    mutating func setQuality(_ quality: QualityChoice, ofAccount id: UUID) {
        updateAccount(id) { $0.quality = quality }
    }

    private mutating func updateAccount(_ id: UUID, _ change: (inout FavoriteAccount) -> Void) {
        guard let macIndex = macs.firstIndex(where: { $0.accounts.contains { $0.id == id } }),
            let index = macs[macIndex].accounts.firstIndex(where: { $0.id == id })
        else { return }
        change(&macs[macIndex].accounts[index])
    }

    private mutating func update(_ id: UUID, _ change: (inout FavoriteMac) -> Void) {
        guard let index = macs.firstIndex(where: { $0.id == id }) else { return }
        change(&macs[index])
    }
}
