nonisolated enum GestureTapProblem: Equatable, Sendable {
    case notTrusted
    case inputMonitoringDenied
    // macOS may let a process create an event tap only once it is opened again after the
    // permission was granted.
    case needsRelaunch
    case failed
}

// When the gesture tap runs, and what the settings say when it cannot.
nonisolated enum GestureTapPolicy {
    static func wantsTap(enabled: Bool, trusted: Bool, keyWindowInFullScreen: Bool) -> Bool {
        enabled && trusted && keyWindowInFullScreen
    }

    static func problem(
        enabled: Bool, trusted: Bool, inputMonitoringDenied: Bool, failed: Bool,
        grantedWhileRunning: Bool
    ) -> GestureTapProblem? {
        guard enabled else { return nil }
        if !trusted { return .notTrusted }
        if inputMonitoringDenied { return .inputMonitoringDenied }
        guard failed else { return nil }
        return grantedWhileRunning ? .needsRelaunch : .failed
    }
}
