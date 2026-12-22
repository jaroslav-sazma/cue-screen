import Foundation

// The keys of the Macs logged in to, in the file screenctl keeps too: a line per host and port
// with the SHA-256 fingerprint of the Mac's key. A damaged line makes the whole file unreadable
// rather than lose a pin by rewriting it.
nonisolated struct KnownServers: Equatable, Sendable {
    struct Entry: Equatable, Sendable {
        let host: String
        let port: UInt16
        let key: [UInt8]
    }

    enum ReadError: Error, Equatable {
        case damagedLine(Int)
    }

    static let keyLength = 32
    private static let header =
        "# The keys of the Macs Cue: Screen & Share logged in to: host, port, key fingerprint.\n"

    private(set) var entries: [Entry] = []

    init() {}

    init(text: String) throws(ReadError) {
        for (number, line) in text.split(separator: "\n", omittingEmptySubsequences: false)
            .enumerated()
        {
            let line = line.trimmingCharacters(in: .whitespaces)
            if line.isEmpty || line.hasPrefix("#") { continue }
            let fields = line.split(whereSeparator: \.isWhitespace)
            guard fields.count == 3, Self.isValidHost(String(fields[0])),
                let port = UInt16(fields[1]),
                let key = Self.key(fromFingerprint: String(fields[2]))
            else {
                throw .damagedLine(number + 1)
            }
            entries.append(Entry(host: Self.normalized(String(fields[0])), port: port, key: key))
        }
    }

    var text: String {
        entries.reduce(into: Self.header) { text, entry in
            text += "\(entry.host) \(entry.port) \(Self.fingerprint(entry.key))\n"
        }
    }

    func key(host: String, port: UInt16) -> [UInt8]? {
        let host = Self.normalized(host)
        return entries.first { $0.host == host && $0.port == port }?.key
    }

    mutating func set(host: String, port: UInt16, key: [UInt8]) {
        precondition(Self.isValidHost(host) && key.count == Self.keyLength)
        forget(host: host, port: port)
        entries.append(Entry(host: Self.normalized(host), port: port, key: key))
    }

    @discardableResult
    mutating func forget(host: String, port: UInt16) -> Bool {
        let host = Self.normalized(host)
        let before = entries.count
        entries.removeAll { $0.host == host && $0.port == port }
        return entries.count != before
    }

    // A host goes into the file as one field of a line, so it must not split or comment one out.
    static func isValidHost(_ host: String) -> Bool {
        !host.isEmpty && !host.hasPrefix("#")
            && !host.unicodeScalars.contains {
                CharacterSet.whitespacesAndNewlines.contains($0)
                    || CharacterSet.controlCharacters.contains($0)
            }
    }

    // As screenctl does: trailing dots go, and only ASCII letters are folded.
    static func normalized(_ host: String) -> String {
        var bytes = Array(host.utf8)
        while bytes.last == UInt8(ascii: ".") { bytes.removeLast() }
        let upper = UInt8(ascii: "A")...UInt8(ascii: "Z")
        return String(decoding: bytes.map { upper.contains($0) ? $0 + 32 : $0 }, as: UTF8.self)
    }

    static func fingerprint(_ key: [UInt8]) -> String {
        "SHA256:" + key.map { String(format: "%02x", $0) }.joined()
    }

    static func key(fromFingerprint text: String) -> [UInt8]? {
        guard text.hasPrefix("SHA256:") else { return nil }
        let hex = Array(text.dropFirst(7).utf8)
        guard hex.count == keyLength * 2 else { return nil }
        var key: [UInt8] = []
        func digit(_ byte: UInt8) -> UInt8? {
            switch byte {
            case UInt8(ascii: "0")...UInt8(ascii: "9"): byte - UInt8(ascii: "0")
            case UInt8(ascii: "a")...UInt8(ascii: "f"): byte - UInt8(ascii: "a") + 10
            case UInt8(ascii: "A")...UInt8(ascii: "F"): byte - UInt8(ascii: "A") + 10
            default: nil
            }
        }
        for at in stride(from: 0, to: hex.count, by: 2) {
            guard let high = digit(hex[at]), let low = digit(hex[at + 1]) else { return nil }
            key.append(high << 4 | low)
        }
        return key
    }
}
