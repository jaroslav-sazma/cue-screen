import Foundation

nonisolated enum SettingsLocation {
    static let directory = "/Library/Application Support/Cue Display"
    static let file = directory + "/settings.plist"
}

nonisolated enum SettingsLoadOutcome: Equatable, Sendable {
    case loaded
    case missing
    case unreadable
    case invalid([DisplaySettingsIssue])
}

nonisolated enum SettingsLoader {
    static func interpret(_ data: Data?, fileExists: Bool) -> (
        settings: DisplaySettings, outcome: SettingsLoadOutcome
    ) {
        guard let data else { return (.default, fileExists ? .unreadable : .missing) }
        guard let decoded = try? PropertyListDecoder().decode(DisplaySettings.self, from: data)
        else {
            return (.default, .unreadable)
        }
        let issues = decoded.issues
        return issues.isEmpty ? (decoded, .loaded) : (.default, .invalid(issues))
    }
}
