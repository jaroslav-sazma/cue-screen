import Foundation
import Security

// Which password: the Keychain item of one account of a favourite, which no other account
// shares, even one with the same user on the same Mac.
nonisolated struct PasswordKey: Hashable, Sendable {
    let account: UUID
    let host: String
    let port: UInt16
    let user: String

    init(account: UUID, host: String, port: UInt16, user: String) {
        self.account = account
        self.host = KnownServers.normalized(host)
        self.port = port
        self.user = user
    }

    var label: String { "Cue Screen — \(user)@\(host)" }
}

nonisolated enum PasswordStoreError: Error, Equatable {
    case keychain(OSStatus)
    case damaged
    case unavailable
}

// Passwords are UTF-8 bytes, which the caller overwrites when it is done with them. A store may
// be used from any thread. One that is not available saves nothing and finds nothing.
nonisolated protocol PasswordStore: AnyObject, Sendable {
    var isAvailable: Bool { get }
    func hasPassword(for key: PasswordKey) throws(PasswordStoreError) -> Bool
    func password(for key: PasswordKey) throws(PasswordStoreError) -> [UInt8]?
    func setPassword(_ password: [UInt8], for key: PasswordKey) throws(PasswordStoreError)
    func deletePassword(for key: PasswordKey) throws(PasswordStoreError)
}

nonisolated extension PasswordStore {
    // Returns the keys whose passwords could not be deleted.
    func deletePasswords(_ keys: Set<PasswordKey>) -> Set<PasswordKey> {
        keys.filter { key in
            do {
                try deletePassword(for: key)
                return false
            } catch {
                return true
            }
        }
    }
}

// Internet password items, one per account: the Mac's host, port and user name, the account's
// identifier as the path, and a security domain of the app's own, so that no other app's item of
// the same user matches. They live in the data protection keychain only, on this Mac, readable
// while it is unlocked. Without `kSecAttrAccessGroup` an item is added to the first access group
// of the app's `keychain-access-groups` entitlement, and a lookup searches all of them. Only a
// build signed with a team's provisioning profile has that entitlement; a build without it saves
// no password.
nonisolated final class KeychainPasswordStore: PasswordStore {
    static let domain = "app.cue.screen"

    let isAvailable: Bool

    convenience init() {
        self.init(available: Self.probe())
    }

    init(available: Bool) {
        isAvailable = available
    }

    // A search that writes nothing and asks for nothing back: without the entitlement the data
    // protection keychain answers errSecMissingEntitlement whether an item exists or not.
    static func probe() -> Bool {
        let query: [String: Any] = [
            kSecClass as String: kSecClassInternetPassword,
            kSecAttrSecurityDomain as String: domain,
            kSecUseDataProtectionKeychain as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        return isAvailable(probeStatus: SecItemCopyMatching(query as CFDictionary, nil))
    }

    static func isAvailable(probeStatus status: OSStatus) -> Bool {
        status != errSecMissingEntitlement
    }

    static func query(for key: PasswordKey) -> [String: Any] {
        [
            kSecClass as String: kSecClassInternetPassword,
            kSecAttrServer as String: key.host,
            kSecAttrPort as String: Int(key.port),
            kSecAttrAccount as String: key.user,
            kSecAttrPath as String: "/" + key.account.uuidString,
            kSecAttrSecurityDomain as String: domain,
            kSecUseDataProtectionKeychain as String: true,
        ]
    }

    static func attributes(for key: PasswordKey, password: [UInt8]) -> [String: Any] {
        var attributes = query(for: key)
        attributes[kSecAttrLabel as String] = key.label
        attributes[kSecValueData as String] = Data(password)
        attributes[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        attributes[kSecAttrSynchronizable as String] = false
        return attributes
    }

    func hasPassword(for key: PasswordKey) throws(PasswordStoreError) -> Bool {
        guard isAvailable else { return false }
        var query = Self.query(for: key)
        query[kSecReturnAttributes as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        switch status {
        case errSecSuccess: return true
        case errSecItemNotFound: return false
        default: throw .keychain(status)
        }
    }

    func password(for key: PasswordKey) throws(PasswordStoreError) -> [UInt8]? {
        guard isAvailable else { return nil }
        var query = Self.query(for: key)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        switch status {
        case errSecSuccess:
            guard let data = result as? Data else { throw .damaged }
            return Array(data)
        case errSecItemNotFound:
            return nil
        default:
            throw .keychain(status)
        }
    }

    func setPassword(_ password: [UInt8], for key: PasswordKey) throws(PasswordStoreError) {
        guard isAvailable else { throw .unavailable }
        let attributes = Self.attributes(for: key, password: password)
        var status = SecItemAdd(attributes as CFDictionary, nil)
        if status == errSecDuplicateItem {
            let update: [String: Any] = [
                kSecValueData as String: attributes[kSecValueData as String] as Any,
                kSecAttrLabel as String: key.label,
            ]
            status = SecItemUpdate(Self.query(for: key) as CFDictionary, update as CFDictionary)
        }
        guard status == errSecSuccess else { throw .keychain(status) }
    }

    func deletePassword(for key: PasswordKey) throws(PasswordStoreError) {
        guard isAvailable else { return }
        let status = SecItemDelete(Self.query(for: key) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw .keychain(status)
        }
    }
}
