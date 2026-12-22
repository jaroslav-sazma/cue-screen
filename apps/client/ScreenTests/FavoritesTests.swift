import CoreGraphics
import Foundation
import Testing

struct FavoritesTests {
    private let key = [UInt8](repeating: 0xab, count: 32)

    private func sample() -> FavoritesLibrary {
        var mac = FavoriteMac(id: UUID(), name: "Mac mini", host: "mac-mini.local")
        mac.bonjourName = "Mac mini"
        mac.macAddress = MACAddress(string: "a4:83:e7:01:02:03")
        mac.wakeNetwork = IPv4Network(string: "192.168.1.0/24")
        mac.pinnedKey = key
        mac.accounts = [
            FavoriteAccount(id: UUID(), user: "anna"),
            FavoriteAccount(
                id: UUID(), user: "Žofie", kind: .console, quality: .full, display: .second,
                locksOnDisconnect: true),
        ]
        mac.accounts[0].frames[.main] = SavedFrame(
            frame: CGRect(x: 10, y: 20, width: 1470, height: 951))
        mac.accounts[0].frames[.second] = SavedFrame(
            frame: CGRect(x: -1920, y: 0, width: 1920, height: 1108))
        var other = FavoriteMac(id: UUID(), name: "", host: "192.0.2.7", port: 5901)
        other.accounts = [FavoriteAccount(id: UUID(), user: "anna")]
        return FavoritesLibrary(macs: [mac, other])
    }

    private func plist(_ root: [String: Any]) throws -> Data {
        try PropertyListSerialization.data(fromPropertyList: root, format: .xml, options: 0)
    }

    @Test func aLibraryReadsBackWhatItWrote() throws {
        let library = sample()
        let decoded = try FavoritesCodec.decode(FavoritesCodec.encode(library))
        #expect(decoded.library == library)
        #expect(decoded.dropped.isEmpty)
        #expect(library.macs[1].title == "192.0.2.7:5901")
        #expect(decoded.library.macs[0].wakeNetwork?.string == "192.168.1.0/24")
        #expect(decoded.library.macs[0].accounts[0].frames.count == 2)
    }

    @Test func valuesOutOfTheirLimitsAreDroppedAndReported() throws {
        let id = UUID().uuidString
        let data = try plist([
            "version": 1,
            "macs": [
                [
                    "id": id, "name": "Mac", "host": "mac.local", "port": 5900,
                    "bonjourName": String(repeating: "x", count: 64),
                    "macAddress": "ff:ff:ff:ff:ff:ff", "pinnedKey": "SHA256:00",
                    "wakeNetwork": "192.168.1.0/24",
                    "accounts": [
                        [
                            "id": UUID().uuidString, "user": "anna", "kind": "someone",
                            "quality": "full", "locksOnDisconnect": "yes",
                            "frames": ["main": ["x": 0.0, "y": 0.0, "width": 0.0, "height": 10.0]],
                        ]
                    ],
                ]
            ],
        ])
        let decoded = try FavoritesCodec.decode(data)
        let mac = try #require(decoded.library.macs.first)
        #expect(mac.bonjourName == nil && mac.macAddress == nil && mac.pinnedKey == nil)
        #expect(mac.wakeNetwork == nil, "no network without a hardware address")
        #expect(mac.accounts.first?.frames.isEmpty == true)
        #expect(mac.accounts.first?.kind == .own)
        #expect(mac.accounts.first?.quality == .full)
        #expect(mac.accounts.first?.locksOnDisconnect == false)
        #expect(decoded.dropped.count == 7)
    }

    @Test func adaptiveIsTheDefaultAndTakesOverFromTheAutomaticNoLongerOffered() throws {
        #expect(FavoriteAccount(id: UUID(), user: "anna").quality == .adaptive)
        let data = try plist([
            "version": 1,
            "macs": [
                [
                    "id": UUID().uuidString, "host": "mac.local", "port": 5900,
                    "accounts": [
                        [
                            "id": UUID().uuidString, "user": "anna", "quality": "automatic",
                            "frames": [
                                "main": [
                                    "x": 0.0, "y": 0.0, "width": 1470.0, "height": 951.0,
                                    "fullScreen": false,
                                ]
                            ],
                        ]
                    ],
                ]
            ],
        ])
        let decoded = try FavoritesCodec.decode(data)
        let account = try #require(decoded.library.macs.first?.accounts.first)
        #expect(account.quality == .adaptive, "Automatic is no longer offered")
        #expect(
            account.frames[.main] == SavedFrame(frame: CGRect(x: 0, y: 0, width: 1470, height: 951))
        )
        #expect(decoded.dropped == ["the quality of account 0 of Mac 0"])
    }

    @Test func aMacOrAnAccountThatCannotBeToldApartMakesTheFileUnreadable() throws {
        func mac(_ fields: [String: Any]) -> [String: Any] {
            ["id": UUID().uuidString, "host": "mac.local", "port": 5900, "accounts": []]
                .merging(fields) { $1 }
        }
        #expect(throws: FavoritesCodec.ReadError.notAPropertyList) {
            try FavoritesCodec.decode(Data("not a list".utf8))
        }
        #expect(throws: FavoritesCodec.ReadError.unknownVersion) {
            try FavoritesCodec.decode(plist(["version": 2, "macs": []]))
        }
        #expect(throws: FavoritesCodec.ReadError.damagedMac(0)) {
            try FavoritesCodec.decode(plist(["version": 1, "macs": [mac(["host": "a b"])]]))
        }
        #expect(throws: FavoritesCodec.ReadError.damagedMac(0)) {
            try FavoritesCodec.decode(plist(["version": 1, "macs": [mac(["port": 0])]]))
        }
        let shared = UUID().uuidString
        #expect(throws: FavoritesCodec.ReadError.damagedMac(1)) {
            try FavoritesCodec.decode(
                plist(["version": 1, "macs": [mac(["id": shared]), mac(["id": shared])]]))
        }
        #expect(throws: FavoritesCodec.ReadError.damagedAccount(mac: 0, account: 0)) {
            try FavoritesCodec.decode(
                plist([
                    "version": 1,
                    "macs": [mac(["accounts": [["id": UUID().uuidString, "user": ""]]])],
                ]))
        }
    }

    @Test func aMacAtAnotherAddressLosesItsKeyAndHardwareAddress() throws {
        var library = sample()
        var mac = library.macs[0]
        mac.name = "Renamed"
        library.save(mac)
        #expect(library.macs[0].pinnedKey == key)
        mac.host = "MAC-MINI.local."
        library.save(mac)
        #expect(library.macs[0].pinnedKey == key)
        mac.port = 5901
        library.save(mac)
        #expect(library.macs[0].pinnedKey == nil && library.macs[0].macAddress == nil)
        #expect(library.macs[0].wakeNetwork == nil)
        #expect(library.macs[0].name == "Renamed")
    }

    @Test func aHardwareAddressTypedWithANewAddressStays() throws {
        var library = sample()
        var mac = library.macs[0]
        let typed = try #require(MACAddress(string: "a4:83:e7:0a:0b:0c"))
        mac.host = "studio.local"
        mac.macAddress = typed
        library.save(mac)
        #expect(library.macs[0].macAddress == typed)
        #expect(library.macs[0].wakeNetwork == nil, "learned again where the Mac is found")
        #expect(library.macs[0].pinnedKey == nil)
    }

    // screenctl's pins are a lookup by address, which a forgotten key must not undo.
    @Test func aKeyPinnedElsewhereIsTakenOnlyByANewMacOrANewAddress() throws {
        let legacy = [UInt8](repeating: 0xcd, count: 32)
        let pinned: (String, UInt16) -> [UInt8]? = { host, port in
            KnownServers.normalized(host) == "studio.local" && port == 5900 ? legacy : nil
        }
        var library = FavoritesLibrary()
        var mac = FavoriteMac(id: UUID(), name: "", host: "Studio.local")
        library.save(mac, pinned: pinned)
        #expect(library.macs[0].pinnedKey == legacy)
        library.forgetKey(of: mac.id)
        mac = try #require(library.mac(mac.id))
        mac.name = "Studio"
        library.save(mac, pinned: pinned)
        #expect(library.macs[0].pinnedKey == nil, "a forgotten key stays forgotten")
        mac.host = "other.local"
        library.save(mac, pinned: pinned)
        #expect(library.macs[0].pinnedKey == nil)
        mac.host = "studio.local"
        library.save(mac, pinned: pinned)
        #expect(library.macs[0].pinnedKey == legacy, "back at the pinned address")
        var typed = FavoriteMac(id: UUID(), name: "", host: "studio.local")
        typed.pinnedKey = key
        library.save(typed, pinned: pinned)
        #expect(library.mac(typed.id)?.pinnedKey == key)
    }

    @Test func whatASessionLearnedAppliesOnlyWhileTheMacIsWhereItReachedIt() throws {
        var library = sample()
        let id = library.macs[1].id
        let address = try #require(MACAddress(string: "02:00:00:00:00:07"))
        let network = try #require(IPv4Network(string: "192.0.2.0/24"))
        let pinnedElsewhere = library.pin(key, for: id, reachedAt: "192.0.2.7", port: 5900)
        let learnedElsewhere = library.learn(
            address, on: network, for: id, reachedAt: "192.0.2.8", port: 5901)
        #expect(!pinnedElsewhere && !learnedElsewhere)
        #expect(library.mac(id)?.pinnedKey == nil && library.mac(id)?.macAddress == nil)
        let pinned = library.pin(key, for: id, reachedAt: "192.0.2.7", port: 5901)
        let pinnedAgain = library.pin(key, for: id, reachedAt: "192.0.2.7", port: 5901)
        #expect(pinned && !pinnedAgain)
        let learned = library.learn(
            address, on: network, for: id, reachedAt: "192.0.2.7", port: 5901)
        #expect(learned && library.mac(id)?.wakeNetwork == network)
        let moved = try #require(IPv4Network(string: "198.51.100.0/24"))
        let relearned = library.learn(
            address, on: moved, for: id, reachedAt: "192.0.2.7", port: 5901)
        #expect(relearned && library.mac(id)?.wakeNetwork == moved, "where it was last found")
        let other = try #require(MACAddress(string: "02:00:00:00:00:08"))
        let replaced = library.learn(
            other, on: network, for: id, reachedAt: "192.0.2.7", port: 5901)
        #expect(!replaced && library.mac(id)?.macAddress == address, "kept until cleared")
    }

    @Test func anIPv4NetworkIsAnAddressMaskedToItsPrefix() throws {
        let network = try #require(IPv4Network(address: [192, 168, 1, 37], prefix: 24))
        #expect(network.string == "192.168.1.0/24")
        #expect(network.contains([192, 168, 1, 200]))
        #expect(!network.contains([192, 168, 2, 1]))
        #expect(
            IPv4Network(address: [10, 1, 2, 3], netmask: [255, 255, 240, 0])?.string
                == "10.1.0.0/20")
        #expect(IPv4Network(address: [10, 1, 2, 3], netmask: [255, 0, 255, 0]) == nil)
        #expect(IPv4Network(address: [10, 1, 2, 3], prefix: 31) == nil, "no broadcast address")
        #expect(IPv4Network(address: [10, 1, 2, 3], prefix: 0) == nil)
        #expect(IPv4Network(string: "172.16.0.0/12")?.prefix == 12)
        #expect(IPv4Network(string: "172.16.0.1/12") == nil, "not masked")
        #expect(IPv4Network(string: "172.16.0.0") == nil)
        #expect(IPv4Network(string: "172.16.0.0/+12") == nil)
        #expect(IPv4Network(string: "256.0.0.0/8") == nil)
        #expect(IPv4Network(string: "10.0.0/8") == nil)
    }

    @Test func aPasswordGoesWithItsAccountOrItsOldName() throws {
        var library = sample()
        let mac = library.macs[0]
        let anna = mac.accounts[0]
        let zofie = mac.accounts[1]
        var renamed = mac
        renamed.accounts[1].user = "zofie"
        let orphaned = library.save(renamed)
        #expect(orphaned == [mac.passwordKey(for: zofie)])
        var twin = FavoriteMac(id: UUID(), name: "Twin", host: "Mac-Mini.local")
        twin.accounts = [FavoriteAccount(id: UUID(), user: "anna")]
        library.save(twin)
        #expect(twin.passwordKey(for: twin.accounts[0]) != mac.passwordKey(for: anna))
        #expect(
            library.remove(mac.id) == [
                mac.passwordKey(for: anna), renamed.passwordKey(for: renamed.accounts[1]),
            ])
        #expect(library.remove(twin.id) == [twin.passwordKey(for: twin.accounts[0])])
        #expect(library.remove(UUID()).isEmpty)
    }

    @Test func accountsAndMacsAreFoundByTheirIdentifiers() {
        var library = sample()
        let mac = library.macs[0]
        let account = mac.accounts[1]
        #expect(library.mac(ofAccount: account.id)?.id == mac.id)
        #expect(library.account(account.id) == account)
        library.setQuality(.adaptive, ofAccount: account.id)
        #expect(library.account(account.id)?.quality == .adaptive)
        library.forgetKey(of: mac.id)
        let frame = SavedFrame(frame: CGRect(x: 1, y: 2, width: 3, height: 4))
        library.remember(frame, role: .main, ofAccount: account.id)
        #expect(library.mac(mac.id)?.pinnedKey == nil)
        #expect(library.account(account.id)?.frames[.main] == frame)
        #expect(library.mac(mac.id)?.accounts[0].frames[.main] != frame, "per account")
    }

    @Test func hardwareAddressesAreUnicastAndReadEitherWay() {
        #expect(MACAddress(string: "A4-83-E7-01-02-03")?.string == "a4:83:e7:01:02:03")
        #expect(MACAddress(string: "a4:83:e7:1:2:3")?.bytes == [0xa4, 0x83, 0xe7, 1, 2, 3])
        #expect(MACAddress(string: "a4:83:e7:01:02") == nil)
        #expect(MACAddress(string: "a4:83:e7:01:02:0g") == nil)
        #expect(MACAddress(string: "a4:83:e7:01:02:003") == nil)
        #expect(MACAddress(string: "00:00:00:00:00:00") == nil)
        #expect(MACAddress(string: "01:00:5e:00:00:01") == nil)
        #expect(MACAddress(bytes: [2, 0, 0, 0, 0]) == nil)
    }

    @Test func theFileIsPrivateAndADamagedOneIsKeptAside() throws {
        let folder = FileManager.default.temporaryDirectory
            .appending(path: "cue-favorites-\(UUID().uuidString)/Cue Screen")
        defer { try? FileManager.default.removeItem(at: folder.deletingLastPathComponent()) }
        let file = FavoritesFile(folder: folder)
        #expect(try file.load().library.macs.isEmpty)
        let library = sample()
        try file.save(library)
        let manager = FileManager.default
        let fileMode = try manager.attributesOfItem(atPath: file.file.path)[.posixPermissions]
        let folderMode = try manager.attributesOfItem(atPath: folder.path)[.posixPermissions]
        #expect(fileMode as? Int == 0o600)
        #expect(folderMode as? Int == 0o700)
        #expect(try file.load().library == library)

        try Data("damaged".utf8).write(to: file.file)
        #expect(throws: FavoritesCodec.ReadError.notAPropertyList) { try file.load() }
        #expect(file.damaged)
        try file.save(FavoritesLibrary())
        #expect(try Data(contentsOf: file.damagedCopy) == Data("damaged".utf8))
        #expect(try file.load().library.macs.isEmpty)
        #expect(!manager.fileExists(atPath: file.file.appendingPathExtension("new").path))
    }
}
