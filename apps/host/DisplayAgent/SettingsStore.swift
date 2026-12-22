import Foundation

final class SettingsStore {
    private(set) var settings: DisplaySettings = .default
    private var source: DispatchSourceFileSystemObject?

    @discardableResult
    func reload() -> DisplaySettings {
        let data = FileManager.default.contents(atPath: SettingsLocation.file)
        let (settings, outcome) = SettingsLoader.interpret(
            data, fileExists: FileManager.default.fileExists(atPath: SettingsLocation.file))
        switch outcome {
        case .loaded:
            Log.agent.notice("Settings loaded: \(settings.displayCount) virtual display(s)")
        case .missing:
            Log.agent.notice("No settings file; using the defaults")
        case .unreadable:
            Log.agent.error("The settings file cannot be read; using the defaults")
        case .invalid(let issues):
            let found = String(describing: issues)
            Log.agent.error(
                "The settings are invalid (\(found, privacy: .public)); using the defaults")
        }
        self.settings = settings
        return settings
    }

    // The settings app replaces the file atomically, which changes the folder's entries, so the
    // folder is watched rather than the file.
    func startWatching(onChange: @escaping () -> Void) {
        let descriptor = open(SettingsLocation.directory, O_EVTONLY)
        guard descriptor >= 0 else {
            Log.agent.notice("The settings folder does not exist; the defaults stay in use")
            return
        }
        let source = DispatchSource.makeFileSystemObjectSource(
            fileDescriptor: descriptor, eventMask: [.write, .rename, .delete], queue: .main)
        source.setEventHandler { [weak self] in
            MainActor.assumeIsolated {
                guard let self else { return }
                let before = self.settings
                if self.reload() != before { onChange() }
            }
        }
        source.setCancelHandler { close(descriptor) }
        source.resume()
        self.source = source
    }
}
