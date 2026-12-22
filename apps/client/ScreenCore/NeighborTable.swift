import Darwin

// The kernel's neighbour table as sysctl dumps it, the ARP entries for IPv4 and the neighbour
// discovery entries for IPv6, as arp -a and ndp -a read them: routing messages, each a header
// and the addresses its rtm_addrs names, the destination first and the link-layer gateway
// second, each padded to four bytes.
nonisolated enum NeighborTable {
    struct Entry: Equatable, Sendable {
        // Four bytes or sixteen.
        let address: [UInt8]
        let hardware: MACAddress
        // The index of the interface the neighbour is on.
        let interface: Int
    }

    static let headerLength = MemoryLayout<rt_msghdr>.size

    static func parse(_ dump: [UInt8], headerLength: Int = headerLength) -> [Entry] {
        var entries: [Entry] = []
        var offset = 0
        while offset + 4 <= dump.count {
            let length = Int(u16(dump, offset))
            guard length >= headerLength, offset + length <= dump.count else { break }
            let message = Array(dump[offset..<offset + length])
            offset += length
            let addresses = UInt32(truncatingIfNeeded: i32(message, 12))
            guard addresses & UInt32(RTA_DST) != 0, addresses & UInt32(RTA_GATEWAY) != 0
            else { continue }
            var at = headerLength
            guard let destination = sockaddr(message, &at), let gateway = sockaddr(message, &at),
                let address = ipAddress(destination), let link = linkAddress(gateway)
            else { continue }
            entries.append(
                Entry(address: address, hardware: link.hardware, interface: link.interface))
        }
        return entries
    }

    // The entry of the first of `addresses` that the table holds.
    static func entry(of addresses: [[UInt8]], in entries: [Entry]) -> Entry? {
        for address in addresses {
            let wanted = comparable(address)
            if let entry = entries.first(where: { comparable($0.address) == wanted }) {
                return entry
            }
        }
        return nil
    }

    // The kernel keeps the scope of a link-local IPv6 address in its third and fourth bytes.
    private static func comparable(_ address: [UInt8]) -> [UInt8] {
        guard address.count == 16, address[0] == 0xfe, address[1] & 0xc0 == 0x80 else {
            return address
        }
        var address = address
        address[2] = 0
        address[3] = 0
        return address
    }

    private static func sockaddr(_ message: [UInt8], _ at: inout Int) -> ArraySlice<UInt8>? {
        guard at < message.count else { return nil }
        let length = Int(message[at])
        let padded = length == 0 ? 4 : (length + 3) & ~3
        guard at + max(length, 2) <= message.count else { return nil }
        let slice = message[at..<at + max(length, 2)]
        at += padded
        return slice
    }

    private static func ipAddress(_ address: ArraySlice<UInt8>) -> [UInt8]? {
        let base = address.startIndex
        switch Int32(address[base + 1]) {
        case AF_INET where address.count >= 8:
            return Array(address[base + 4..<base + 8])
        case AF_INET6 where address.count >= 24:
            return Array(address[base + 8..<base + 24])
        default:
            return nil
        }
    }

    // sockaddr_dl: length, family, index in host order, type, name length, address length,
    // selector length, then the name and the address.
    private static func linkAddress(_ address: ArraySlice<UInt8>) -> (
        hardware: MACAddress, interface: Int
    )? {
        let base = address.startIndex
        guard address.count >= 8, Int32(address[base + 1]) == AF_LINK else { return nil }
        let interface = Int(UInt16(address[base + 2]) | UInt16(address[base + 3]) << 8)
        let nameLength = Int(address[base + 5])
        let addressLength = Int(address[base + 6])
        let start = base + 8 + nameLength
        guard addressLength == 6, start + 6 <= address.endIndex,
            let hardware = MACAddress(bytes: Array(address[start..<start + 6]))
        else { return nil }
        return (hardware, interface)
    }

    private static func u16(_ bytes: [UInt8], _ at: Int) -> UInt16 {
        UInt16(bytes[at]) | UInt16(bytes[at + 1]) << 8
    }

    private static func i32(_ bytes: [UInt8], _ at: Int) -> Int32 {
        Int32(bitPattern: (0..<4).reduce(0) { $0 | UInt32(bytes[at + $1]) << (8 * $1) })
    }
}
