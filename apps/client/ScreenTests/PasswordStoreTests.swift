import Foundation
import Security
import Testing

nonisolated final class MemoryPasswordStore: PasswordStore, @unchecked Sendable {
    private(set) var items: [PasswordKey: [UInt8]] = [:]
    var failure: PasswordStoreError?
    let isAvailable = true

    func hasPassword(for key: PasswordKey) throws(PasswordStoreError) -> Bool {
        if let failure { throw failure }
        return items[key] != nil
    }

    func password(for key: PasswordKey) throws(PasswordStoreError) -> [UInt8]? {
        if let failure { throw failure }
        return items[key]
    }

    func setPassword(_ password: [UInt8], for key: PasswordKey) throws(PasswordStoreError) {
        if let failure { throw failure }
        items[key] = password
    }

    func deletePassword(for key: PasswordKey) throws(PasswordStoreError) {
        if let failure { throw failure }
        items[key] = nil
    }
}

struct PasswordStoreTests {
    private static let account = UUID()
    private let key = PasswordKey(
        account: PasswordStoreTests.account, host: "Mac-Mini.local.", port: 5900, user: "anna")

    @Test func aKeyFoldsTheHostAsThePinsDoAndBelongsToOneAccount() {
        #expect(
            key
                == PasswordKey(
                    account: Self.account, host: "mac-mini.local", port: 5900, user: "anna"))
        #expect(
            key
                != PasswordKey(
                    account: Self.account, host: "mac-mini.local", port: 5900, user: "Anna"))
        #expect(
            key != PasswordKey(account: UUID(), host: "mac-mini.local", port: 5900, user: "anna"))
        #expect(key.label == "Cue Screen — anna@mac-mini.local")
    }

    @Test func removingAMacDeletesThePasswordsOfItsAccounts() throws {
        let store = MemoryPasswordStore()
        var library = FavoritesLibrary()
        var mac = FavoriteMac(id: UUID(), name: "Mac", host: "mac-mini.local")
        mac.accounts = [FavoriteAccount(id: UUID(), user: "anna")]
        library.save(mac)
        let saved = mac.passwordKey(for: mac.accounts[0])
        try store.setPassword(Array("secret".utf8), for: saved)
        try store.setPassword(Array("other".utf8), for: key)
        let failed = store.deletePasswords(library.remove(mac.id))
        #expect(failed.isEmpty)
        #expect(store.items.keys.sorted { $0.user < $1.user } == [key])
        store.failure = .keychain(errSecInteractionNotAllowed)
        #expect(store.deletePasswords([key]) == [key])
    }

    @Test func theKeychainItemIsThisDevicesOnlyAndOnlyWhileUnlocked() {
        let attributes = KeychainPasswordStore.attributes(for: key, password: Array("secret".utf8))
        #expect(attributes[kSecClass as String] as? String == kSecClassInternetPassword as String)
        #expect(attributes[kSecAttrServer as String] as? String == "mac-mini.local")
        #expect(attributes[kSecAttrPort as String] as? Int == 5900)
        #expect(attributes[kSecAttrAccount as String] as? String == "anna")
        #expect(attributes[kSecAttrPath as String] as? String == "/" + Self.account.uuidString)
        #expect(attributes[kSecAttrSecurityDomain as String] as? String == "app.cue.screen")
        #expect(attributes[kSecAttrLabel as String] as? String == key.label)
        #expect(attributes[kSecUseDataProtectionKeychain as String] as? Bool == true)
        #expect(
            attributes[kSecAttrAccessible as String] as? String
                == kSecAttrAccessibleWhenUnlockedThisDeviceOnly as String)
        #expect(attributes[kSecAttrSynchronizable as String] as? Bool == false)
        #expect(attributes[kSecAttrAccessGroup as String] == nil, "the entitlement's group")
        let query = KeychainPasswordStore.query(for: key)
        #expect(query[kSecUseDataProtectionKeychain as String] as? Bool == true)
        #expect(query[kSecValueData as String] == nil)
    }

    @Test func onlyAMissingEntitlementMakesTheKeychainUnavailable() {
        #expect(!KeychainPasswordStore.isAvailable(probeStatus: errSecMissingEntitlement))
        #expect(KeychainPasswordStore.isAvailable(probeStatus: errSecItemNotFound))
        #expect(KeychainPasswordStore.isAvailable(probeStatus: errSecSuccess))
    }

    @Test func anUnavailableKeychainSavesNothingAndFindsNothing() throws {
        let store = KeychainPasswordStore(available: false)
        #expect(!store.isAvailable)
        #expect(throws: PasswordStoreError.unavailable) {
            try store.setPassword(Array("secret".utf8), for: key)
        }
        #expect(try store.password(for: key) == nil)
        #expect(try !store.hasPassword(for: key))
        try store.deletePassword(for: key)
        #expect(store.deletePasswords([key]).isEmpty)
    }

    // Asks this Mac's data protection keychain, and writes to it where the test runner has the
    // entitlement, so it runs only when asked: CUE_KEYCHAIN_TESTS=1.
    @Test(.enabled(if: ProcessInfo.processInfo.environment["CUE_KEYCHAIN_TESTS"] == "1"))
    func theKeychainKeepsReplacesAndDeletesAPassword() throws {
        let store = KeychainPasswordStore()
        let key = PasswordKey(
            account: UUID(), host: "cue-test.invalid", port: 5999, user: "test")
        defer { try? store.deletePassword(for: key) }
        #expect(try store.password(for: key) == nil)
        guard store.isAvailable else {
            #expect(throws: PasswordStoreError.unavailable) {
                try store.setPassword(Array("first".utf8), for: key)
            }
            return
        }
        try store.setPassword(Array("first".utf8), for: key)
        try store.setPassword(Array("second".utf8), for: key)
        #expect(try store.password(for: key) == Array("second".utf8))
        #expect(try store.hasPassword(for: key))
        try store.deletePassword(for: key)
        #expect(try !store.hasPassword(for: key))
        #expect(try store.password(for: key) == nil)
    }
}
