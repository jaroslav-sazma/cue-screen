import Foundation

// A file only its owner may read, in a folder only its owner may enter: a new file is written
// whole and moved over the old one.
nonisolated enum PrivateFile {
    static func read(_ file: URL) throws -> Data? {
        do {
            return try Data(contentsOf: file)
        } catch CocoaError.fileReadNoSuchFile {
            return nil
        }
    }

    static func write(_ data: Data, to file: URL) throws {
        let manager = FileManager.default
        let folder = file.deletingLastPathComponent()
        try manager.createDirectory(
            at: folder, withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700])
        // Not through a link: the folder itself is narrowed to its owner.
        let attributes = try manager.attributesOfItem(atPath: folder.path)
        guard attributes[.type] as? FileAttributeType == .typeDirectory else {
            throw CocoaError(.fileWriteInvalidFileName)
        }
        if let mode = attributes[.posixPermissions] as? Int, mode & 0o077 != 0 {
            try manager.setAttributes([.posixPermissions: 0o700], ofItemAtPath: folder.path)
        }
        let temporary = file.appendingPathExtension("new")
        try? manager.removeItem(at: temporary)
        let descriptor = open(temporary.path, O_WRONLY | O_CREAT | O_EXCL, 0o600)
        guard descriptor >= 0 else { throw posixError() }
        let handle = FileHandle(fileDescriptor: descriptor, closeOnDealloc: true)
        do {
            try handle.write(contentsOf: data)
            try handle.synchronize()
            try handle.close()
        } catch {
            try? manager.removeItem(at: temporary)
            throw error
        }
        guard rename(temporary.path, file.path) == 0 else {
            let error = posixError()
            try? manager.removeItem(at: temporary)
            throw error
        }
    }

    private static func posixError() -> POSIXError {
        POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO)
    }
}

// The favourites file in a folder of its own, as Application Support holds it for the app. A
// file that cannot be read is kept as it is until the next save, which first moves it aside.
nonisolated final class FavoritesFile {
    let file: URL
    private(set) var damaged = false

    init(folder: URL) {
        file = folder.appending(path: "favorites.plist")
    }

    var damagedCopy: URL { file.appendingPathExtension("damaged") }

    func load() throws -> FavoritesCodec.Decoded {
        damaged = false
        do {
            guard let data = try PrivateFile.read(file) else {
                return FavoritesCodec.Decoded(library: FavoritesLibrary(), dropped: [])
            }
            return try FavoritesCodec.decode(data)
        } catch {
            damaged = true
            throw error
        }
    }

    func save(_ library: FavoritesLibrary) throws {
        if damaged {
            let manager = FileManager.default
            if manager.fileExists(atPath: file.path) {
                try? manager.removeItem(at: damagedCopy)
                try manager.moveItem(at: file, to: damagedCopy)
            }
            damaged = false
        }
        try PrivateFile.write(FavoritesCodec.encode(library), to: file)
    }
}
