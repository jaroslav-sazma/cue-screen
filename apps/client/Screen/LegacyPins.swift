import Foundation

// The pins of screenctl, in the file the app also wrote before it kept its Macs as favourites:
// a Mac pinned there is trusted when it becomes a favourite. The app never writes the file.
nonisolated enum LegacyPins {
    static func key(host: String, port: UInt16) -> [UInt8]? {
        let support = FileManager.default.urls(
            for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let file = support.appending(path: "Cue Screen/known-servers")
        do {
            guard let data = try PrivateFile.read(file) else { return nil }
            return try KnownServers(text: String(decoding: data, as: UTF8.self))
                .key(host: host, port: port)
        } catch {
            Log.pins.error(
                "The keys pinned by screenctl could not be read: \(Log.summary(error), privacy: .public)"
            )
            return nil
        }
    }
}
