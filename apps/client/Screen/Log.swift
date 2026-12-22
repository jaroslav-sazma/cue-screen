import Foundation
import os

nonisolated enum Log {
    static let session = Logger(subsystem: "app.cue.screen", category: "session")
    static let render = Logger(subsystem: "app.cue.screen", category: "render")
    static let pins = Logger(subsystem: "app.cue.screen", category: "pins")
    static let input = Logger(subsystem: "app.cue.screen", category: "input")
    static let clipboard = Logger(subsystem: "app.cue.screen", category: "clipboard")
    static let wake = Logger(subsystem: "app.cue.screen", category: "wake")
    static let favorites = Logger(subsystem: "app.cue.screen", category: "favorites")
    // Intervals for Instruments: a frame from the core's word that it is ready until the screen
    // shows it, and an input message from the event until the core has sent it.
    static let latency = OSSignposter(subsystem: "app.cue.screen", category: "latency")

    // The domain and the code of an error alone: the description of a file's error names its
    // path, which names the user's home folder.
    static func summary(_ error: any Error) -> String {
        let error = error as NSError
        return "\(error.domain) \(error.code)"
    }
}
