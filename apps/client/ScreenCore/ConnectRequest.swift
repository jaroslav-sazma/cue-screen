import Foundation

nonisolated enum SessionKind: String, Sendable {
    case own
    case console
}

nonisolated enum QualityChoice: String, Sendable {
    case adaptive
    case full
}

// What the connect form asks for, checked before anything is sent.
nonisolated struct ConnectRequest: Equatable, Sendable {
    static let defaultPort: UInt16 = 5900
    // The protocol's limits, in bytes of UTF-8: the login's, and the request for a session of
    // one's own, which also caps the password.
    static let maxUserBytes = 234
    static let maxOwnSessionBytes = 63

    let host: String
    let port: UInt16
    let user: String

    enum Problem: Error, Equatable, Sendable {
        case noHost
        case invalidHost
        case invalidPort
        case noUser
        case userTooLong
        case userTooLongForOwnSession
        case passwordTooLongForOwnSession
    }

    // The host may carry its port, as host:port or [IPv6 address]:port.
    static func make(
        host rawHost: String, user rawUser: String, kind: SessionKind, passwordBytes: Int
    ) -> Result<Self, Problem> {
        var host = rawHost.trimmingCharacters(in: .whitespaces)
        var port = defaultPort
        if host.hasPrefix("["), let close = host.firstIndex(of: "]") {
            let rest = host[host.index(after: close)...]
            let address = String(host[host.index(after: host.startIndex)..<close])
            if !rest.isEmpty {
                guard rest.hasPrefix(":"), let parsed = UInt16(rest.dropFirst()), parsed > 0 else {
                    return .failure(.invalidPort)
                }
                port = parsed
            }
            host = address
        } else if host.filter({ $0 == ":" }).count == 1, let colon = host.firstIndex(of: ":") {
            guard let parsed = UInt16(host[host.index(after: colon)...]), parsed > 0 else {
                return .failure(.invalidPort)
            }
            port = parsed
            host = String(host[..<colon])
        }
        return make(
            host: host, port: port, user: rawUser, kind: kind, passwordBytes: passwordBytes)
    }

    // What the form shows for a host and its port, and reads back as the same two.
    static func address(host: String, port: UInt16) -> String {
        if port == defaultPort { return host }
        return host.contains(":") ? "[\(host)]:\(port)" : "\(host):\(port)"
    }

    static func make(
        host: String, port: UInt16, user rawUser: String, kind: SessionKind, passwordBytes: Int
    ) -> Result<Self, Problem> {
        let user = rawUser.trimmingCharacters(in: .whitespaces)
        guard !host.isEmpty else { return .failure(.noHost) }
        guard KnownServers.isValidHost(host), host.utf8.count <= 255 else {
            return .failure(.invalidHost)
        }
        guard port > 0 else { return .failure(.invalidPort) }
        guard !user.isEmpty else { return .failure(.noUser) }
        guard user.utf8.count <= maxUserBytes else { return .failure(.userTooLong) }
        if kind == .own {
            guard user.utf8.count <= maxOwnSessionBytes else {
                return .failure(.userTooLongForOwnSession)
            }
            guard passwordBytes <= maxOwnSessionBytes else {
                return .failure(.passwordTooLongForOwnSession)
            }
        }
        return .success(ConnectRequest(host: host, port: port, user: user))
    }
}
