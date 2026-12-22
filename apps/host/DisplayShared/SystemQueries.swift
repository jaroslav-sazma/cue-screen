import CoreGraphics

nonisolated enum SystemQueries {
    // The session's own flag: when Screen Sharing logs a user in to a session in the background,
    // macOS reports that user as the console user although another session is at the console.
    static var isThisSessionAtConsole: Bool {
        guard let session = CGSessionCopyCurrentDictionary() as? [String: Any] else { return false }
        return session[kCGSessionOnConsoleKey] as? Bool ?? false
    }

    static func onlineDisplays() -> [OnlineDisplay] {
        var count: UInt32 = 0
        guard CGGetOnlineDisplayList(0, nil, &count) == .success, count > 0 else { return [] }
        var ids = [CGDirectDisplayID](repeating: 0, count: Int(count))
        guard CGGetOnlineDisplayList(count, &ids, &count) == .success else { return [] }
        return ids.prefix(Int(count)).map { id in
            OnlineDisplay(
                id: id,
                identity: DisplayIdentity(
                    vendor: CGDisplayVendorNumber(id), product: CGDisplayModelNumber(id),
                    serial: CGDisplaySerialNumber(id)))
        }
    }
}
