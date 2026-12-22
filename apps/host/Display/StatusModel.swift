import AppKit
import CoreGraphics
import Observation

@Observable
final class StatusModel {
    struct DisplayRow: Identifiable, Equatable {
        let id: UInt32
        let kind: DisplayClass
        let points: CGSize
        let pixels: CGSize
        let isMain: Bool
    }

    private(set) var status: DisplayStatus = .noVirtualDisplay
    private(set) var displays: [DisplayRow] = []

    @ObservationIgnored private var started = false
    @ObservationIgnored private var observers: [NSObjectProtocol] = []
    @ObservationIgnored private var applications: NSKeyValueObservation?
    @ObservationIgnored private lazy var displayObserver = DisplayObserver { [weak self] _ in
        self?.refresh()
    }
    @ObservationIgnored private let agentBundleID = Bundle(
        url: Bundle.main.bundleURL.appending(path: "Contents/Helpers/Cue Display Agent.app")
    )?.bundleIdentifier

    func start() {
        guard !started else { return }
        started = true
        displayObserver.start()
        // The launch and termination notifications leave out apps without a Dock icon, such as
        // the agent; the list of running applications includes them.
        applications = NSWorkspace.shared.observe(\.runningApplications) { [weak self] _, _ in
            DispatchQueue.main.async { self?.refresh() }
        }
        let center = NSWorkspace.shared.notificationCenter
        for name in [
            NSWorkspace.sessionDidBecomeActiveNotification,
            NSWorkspace.sessionDidResignActiveNotification,
        ] {
            observers.append(
                center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                    MainActor.assumeIsolated { self?.refresh() }
                })
        }
        refresh()
    }

    func refresh() {
        let atConsole = SystemQueries.isThisSessionAtConsole
        let online = SystemQueries.onlineDisplays()
        let agentRunning =
            agentBundleID.map {
                NSRunningApplication.runningApplications(withBundleIdentifier: $0)
                    .contains { !$0.isTerminated }
            } ?? false
        status = DisplayStatusEvaluator.status(
            agentRunning: agentRunning, atConsole: atConsole,
            displays: online)
        displays = online.map { display in
            let mode = CGDisplayCopyDisplayMode(display.id)
            return DisplayRow(
                id: display.id, kind: DisplayClassifier.classify(display),
                points: CGDisplayBounds(display.id).size,
                pixels: CGSize(width: mode?.pixelWidth ?? 0, height: mode?.pixelHeight ?? 0),
                isMain: CGDisplayIsMain(display.id) != 0)
        }
    }
}
