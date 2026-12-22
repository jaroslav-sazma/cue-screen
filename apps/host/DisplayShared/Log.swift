import os

nonisolated enum Log {
    static let agent = Logger(subsystem: "app.cue.display", category: "agent")
    static let app = Logger(subsystem: "app.cue.display", category: "app")
}
