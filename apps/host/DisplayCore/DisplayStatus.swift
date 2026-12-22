nonisolated enum DisplayStatus: Equatable, Sendable {
    case agentNotRunning
    case notAtConsole
    case monitorInUse
    case virtualDisplaysInUse(Int)
    case noVirtualDisplay
}

nonisolated enum DisplayStatusEvaluator {
    static func status(agentRunning: Bool, atConsole: Bool, displays: [OnlineDisplay])
        -> DisplayStatus
    {
        guard agentRunning else { return .agentNotRunning }
        guard atConsole else { return .notAtConsole }
        let classes = displays.map { DisplayClassifier.classify($0) }
        if classes.contains(.physical) { return .monitorInUse }
        let own = classes.filter { $0 == .cue }.count
        return own > 0 ? .virtualDisplaysInUse(own) : .noVirtualDisplay
    }
}
