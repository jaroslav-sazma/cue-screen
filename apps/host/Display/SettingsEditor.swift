import Foundation
import Observation

@Observable
final class SettingsEditor {
    enum Access: Equatable {
        case editable
        case administratorOnly
        case notInstalled
    }

    private(set) var saved: DisplaySettings = .default
    private(set) var savedOutcome: SettingsLoadOutcome = .missing
    private(set) var access: Access = .notInstalled
    private(set) var saveError: String?
    private(set) var appliedInBackground = false
    var draft: DisplaySettings = .default

    var issues: [DisplaySettingsIssue] { draft.issues }
    var hasChanges: Bool { draft != saved }
    // Saved from a session in the background, whose displays keep the sizes they started with.
    var showsBackgroundNote: Bool { appliedInBackground && !hasChanges }
    // A file that cannot be read or holds invalid values is replaced even by unchanged defaults.
    var savedFileNeedsReplacing: Bool {
        switch savedOutcome {
        case .unreadable, .invalid: true
        case .loaded, .missing: false
        }
    }
    var canApply: Bool {
        access == .editable && (hasChanges || savedFileNeedsReplacing) && issues.isEmpty
    }

    func reload() {
        let data = FileManager.default.contents(atPath: SettingsLocation.file)
        (saved, savedOutcome) = SettingsLoader.interpret(
            data, fileExists: FileManager.default.fileExists(atPath: SettingsLocation.file))
        draft = saved
        saveError = nil
        appliedInBackground = false
        var isDirectory: ObjCBool = false
        if !FileManager.default.fileExists(
            atPath: SettingsLocation.directory, isDirectory: &isDirectory)
            || !isDirectory.boolValue
        {
            access = .notInstalled
        } else if FileManager.default.isWritableFile(atPath: SettingsLocation.directory) {
            access = .editable
        } else {
            access = .administratorOnly
        }
    }

    func apply(atConsole: Bool) {
        guard canApply else { return }
        do {
            let encoder = PropertyListEncoder()
            encoder.outputFormat = .xml
            try replaceSettingsFile(with: encoder.encode(draft))
            saved = draft
            savedOutcome = .loaded
            saveError = nil
            appliedInBackground = !atConsole
            Log.app.notice("Settings saved")
        } catch {
            saveError = error.localizedDescription
            Log.app.error(
                "Saving the settings failed: \(error.localizedDescription, privacy: .public)")
        }
    }

    // The file is complete and readable by every user's agent, whatever the umask of the user
    // saving it, before it takes the place of the old one; the agents watch the folder for that.
    private func replaceSettingsFile(with data: Data) throws {
        let temporary = SettingsLocation.directory + "/.settings.plist.\(getpid())"
        do {
            try data.write(to: URL(filePath: temporary))
            try FileManager.default.setAttributes(
                [.posixPermissions: 0o644], ofItemAtPath: temporary)
            guard rename(temporary, SettingsLocation.file) == 0 else {
                throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO)
            }
        } catch {
            try? FileManager.default.removeItem(atPath: temporary)
            throw error
        }
    }

    func revert() {
        draft = saved
        saveError = nil
        appliedInBackground = false
    }

    func restoreDefaults() {
        draft = .default
    }
}
