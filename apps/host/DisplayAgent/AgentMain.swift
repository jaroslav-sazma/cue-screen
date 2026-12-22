import AppKit

@main
enum AgentMain {
    static func main() {
        let app = NSApplication.shared
        let delegate = AgentDelegate()
        app.delegate = delegate
        // The application holds its delegate weakly, and an optimized build may end the local's
        // lifetime before run() would otherwise call it.
        withExtendedLifetime(delegate) { app.run() }
    }
}

final class AgentDelegate: NSObject, NSApplicationDelegate {
    private var coordinator: Coordinator?

    func applicationDidFinishLaunching(_ notification: Notification) {
        guard Self.isOnlyAgentOfThisUser() else {
            Log.agent.notice("Another agent already runs in this session; exiting")
            NSApp.terminate(nil)
            return
        }
        let coordinator = Coordinator()
        self.coordinator = coordinator
        coordinator.start()
    }

    // A user has one graphical session, so a lock in the user's temporary folder keeps one agent
    // per session. The kernel holds it until the process ends, so two agents started at the same
    // moment cannot both take it. The descriptor stays open for the life of the process.
    private static func isOnlyAgentOfThisUser() -> Bool {
        let name = (Bundle.main.bundleIdentifier ?? "app.cue.display.agent") + ".lock"
        let path = FileManager.default.temporaryDirectory.appending(path: name).path
        let descriptor = open(path, O_CREAT | O_RDONLY | O_EXLOCK | O_NONBLOCK | O_CLOEXEC, 0o600)
        if descriptor >= 0 { return true }
        let error = errno
        if error == EWOULDBLOCK { return false }
        Log.agent.error("The single-agent lock could not be opened: \(error); going on without it")
        return true
    }
}
