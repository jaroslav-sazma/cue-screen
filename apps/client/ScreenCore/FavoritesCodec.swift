import CoreGraphics
import Foundation

// The favourites as a property list. Reading checks every value against fixed limits: an
// optional value out of them is dropped and reported, while a Mac or an account that cannot be
// told apart makes the whole file unreadable rather than be lost by the next save.
nonisolated enum FavoritesCodec {
    static let version = 1
    static let maxNameLength = 256
    // The longest instance name DNS-SD has, in bytes.
    static let maxBonjourBytes = 63

    enum ReadError: Error, Equatable {
        case notAPropertyList
        case unknownVersion
        case tooMany
        case damagedMac(Int)
        case damagedAccount(mac: Int, account: Int)
    }

    struct Decoded: Equatable {
        let library: FavoritesLibrary
        // What was out of its limits and dropped, for the log.
        let dropped: [String]
    }

    static func encode(_ library: FavoritesLibrary) throws -> Data {
        let macs: [[String: Any]] = library.macs.map { mac in
            var entry: [String: Any] = [
                "id": mac.id.uuidString, "name": mac.name, "host": mac.host,
                "port": Int(mac.port),
                "accounts": mac.accounts.map { account -> [String: Any] in
                    var entry: [String: Any] = [
                        "id": account.id.uuidString, "user": account.user,
                        "kind": account.kind.rawValue, "quality": account.quality.rawValue,
                        "display": account.display.rawValue,
                        "locksOnDisconnect": account.locksOnDisconnect,
                    ]
                    if !account.frames.isEmpty {
                        entry["frames"] = Dictionary(
                            uniqueKeysWithValues: account.frames.map { role, saved in
                                (
                                    role.rawValue,
                                    [
                                        "x": saved.frame.minX, "y": saved.frame.minY,
                                        "width": saved.frame.width,
                                        "height": saved.frame.height,
                                    ] as [String: Any]
                                )
                            })
                    }
                    return entry
                },
            ]
            entry["bonjourName"] = mac.bonjourName
            entry["macAddress"] = mac.macAddress?.string
            entry["wakeNetwork"] = mac.wakeNetwork?.string
            entry["pinnedKey"] = mac.pinnedKey.map(KnownServers.fingerprint)
            return entry
        }
        return try PropertyListSerialization.data(
            fromPropertyList: ["version": version, "macs": macs], format: .xml, options: 0)
    }

    static func decode(_ data: Data) throws(ReadError) -> Decoded {
        guard
            let root = try? PropertyListSerialization.propertyList(from: data, format: nil)
                as? [String: Any]
        else { throw .notAPropertyList }
        guard root["version"] as? Int == version else { throw .unknownVersion }
        guard let entries = root["macs"] as? [Any] else { throw .notAPropertyList }
        guard entries.count <= FavoritesLibrary.maxMacs else { throw .tooMany }
        var dropped: [String] = []
        var macs: [FavoriteMac] = []
        var ids = Set<UUID>()
        for (index, entry) in entries.enumerated() {
            guard let entry = entry as? [String: Any], let id = uuid(entry["id"]),
                ids.insert(id).inserted, let host = entry["host"] as? String,
                isValidHost(host), let port = entry["port"] as? Int, (1...65535).contains(port),
                let accountEntries = entry["accounts"] as? [Any],
                accountEntries.count <= FavoritesLibrary.maxAccounts
            else { throw .damagedMac(index) }
            var mac = FavoriteMac(id: id, name: "", host: host, port: UInt16(port))
            if let name = entry["name"] as? String, name.count <= maxNameLength {
                mac.name = name
            } else if entry["name"] != nil {
                dropped.append("the name of Mac \(index)")
            }
            if let name = entry["bonjourName"] {
                if let name = name as? String, !name.isEmpty, name.utf8.count <= maxBonjourBytes {
                    mac.bonjourName = name
                } else {
                    dropped.append("the Bonjour name of Mac \(index)")
                }
            }
            if let address = entry["macAddress"] {
                if let address = address as? String, let parsed = MACAddress(string: address) {
                    mac.macAddress = parsed
                } else {
                    dropped.append("the hardware address of Mac \(index)")
                }
            }
            if let network = entry["wakeNetwork"] {
                if let network = network as? String, let parsed = IPv4Network(string: network),
                    mac.macAddress != nil
                {
                    mac.wakeNetwork = parsed
                } else {
                    dropped.append("the wake network of Mac \(index)")
                }
            }
            if let pin = entry["pinnedKey"] {
                if let pin = pin as? String, let key = KnownServers.key(fromFingerprint: pin) {
                    mac.pinnedKey = key
                } else {
                    dropped.append("the pinned key of Mac \(index)")
                }
            }
            for (number, accountEntry) in accountEntries.enumerated() {
                guard let accountEntry = accountEntry as? [String: Any],
                    let accountID = uuid(accountEntry["id"]), ids.insert(accountID).inserted,
                    let user = accountEntry["user"] as? String, isValidUser(user)
                else { throw .damagedAccount(mac: index, account: number) }
                var account = FavoriteAccount(id: accountID, user: user)
                func value<T: RawRepresentable<String>>(_ key: String, _ fallback: T) -> T {
                    guard let raw = accountEntry[key] else { return fallback }
                    if let raw = raw as? String, let parsed = T(rawValue: raw) { return parsed }
                    dropped.append("the \(key) of account \(number) of Mac \(index)")
                    return fallback
                }
                account.kind = value("kind", SessionKind.own)
                account.quality = value("quality", QualityChoice.adaptive)
                account.display = value("display", DisplayChoice.automatic)
                if let locks = accountEntry["locksOnDisconnect"] {
                    if let locks = locks as? Bool {
                        account.locksOnDisconnect = locks
                    } else {
                        dropped.append("the lock setting of account \(number) of Mac \(index)")
                    }
                }
                if let frames = accountEntry["frames"] {
                    if let frames = frames as? [String: Any] {
                        for (name, value) in frames {
                            guard let role = WindowRole(rawValue: name), let saved = frame(value)
                            else {
                                dropped.append(
                                    "a window frame of account \(number) of Mac \(index)")
                                continue
                            }
                            account.frames[role] = saved
                        }
                    } else {
                        dropped.append("the window frames of account \(number) of Mac \(index)")
                    }
                }
                mac.accounts.append(account)
            }
            macs.append(mac)
        }
        return Decoded(library: FavoritesLibrary(macs: macs), dropped: dropped)
    }

    static func isValidHost(_ host: String) -> Bool {
        KnownServers.isValidHost(host) && host.utf8.count <= 255
    }

    static func isValidUser(_ user: String) -> Bool {
        !user.isEmpty && user.utf8.count <= ConnectRequest.maxUserBytes
    }

    private static func uuid(_ value: Any?) -> UUID? {
        (value as? String).flatMap(UUID.init(uuidString:))
    }

    // A frame within the coordinates any arrangement of monitors could have.
    private static func frame(_ value: Any) -> SavedFrame? {
        guard let value = value as? [String: Any],
            let x = value["x"] as? Double, let y = value["y"] as? Double,
            let width = value["width"] as? Double, let height = value["height"] as? Double
        else { return nil }
        let limit = 100_000.0
        guard [x, y, width, height].allSatisfy({ $0.isFinite && abs($0) <= limit }),
            width >= 1, height >= 1
        else { return nil }
        return SavedFrame(frame: CGRect(x: x, y: y, width: width, height: height))
    }
}
