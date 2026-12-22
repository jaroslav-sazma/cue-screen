import AppKit
import CoreGraphics

final class Coordinator {
    private static let activationTimeout: Duration = .seconds(5)

    private let settings = SettingsStore()
    private let virtual = VirtualDisplayController()
    private let available = CueVirtualDisplay.isAvailable()
    private lazy var console = ConsoleObserver { [weak self] in
        self?.allowRetry("the console user changed")
    }
    private lazy var displays = DisplayObserver { [weak self] display in
        self?.displaysChanged(display)
    }
    private var state = AgentState()
    private var reconcileScheduled = false
    private var activationDeadline: Task<Void, Never>?
    private var settling = MonitorSettling()
    private var settleTimer: Task<Void, Never>?
    private var observingDisplays = false
    private var lastWanted: DesiredDisplays?
    private var situationObservers: [NSObjectProtocol] = []

    func start() {
        if !available {
            Log.agent.error("The virtual display API of this macOS is not available; doing nothing")
        }
        settings.reload()
        settings.startWatching { [weak self] in self?.allowRetry("the settings changed") }
        virtual.onTerminatedBySystem = { [weak self] in
            self?.handle(.terminatedBySystem)
            self?.scheduleReconcile()
        }
        console.start()
        let center = NSWorkspace.shared.notificationCenter
        for (name, situation) in [
            (NSWorkspace.didWakeNotification, "the Mac woke"),
            (NSWorkspace.screensDidWakeNotification, "the displays woke"),
            (NSWorkspace.sessionDidBecomeActiveNotification, "the session became active"),
            (NSWorkspace.sessionDidResignActiveNotification, "the session resigned active"),
        ] {
            situationObservers.append(
                center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                    MainActor.assumeIsolated { self?.allowRetry(situation) }
                })
        }
        scheduleReconcile()
    }

    private func allowRetry(_ situation: String) {
        Log.agent.notice("New situation: \(situation, privacy: .public)")
        handle(.retryAllowed)
        scheduleReconcile()
    }

    // A display the failed creation made and released does not count, so that it does not use up
    // the attempts; the bound in the reducer is what keeps a creation from retrying itself.
    private func displaysChanged(_ display: CGDirectDisplayID) {
        if !virtual.idsOfLastFailedCreation.contains(display) {
            let failed = state.creationFailed
            handle(.displaysChanged)
            if failed, !state.creationFailed {
                Log.agent.notice("The displays changed; creating the virtual displays again")
            }
        }
        scheduleReconcile()
    }

    // Display and console notifications come in bursts, and the agent's own reconfiguration
    // causes more, some of them synchronously inside the configuring call; they are folded into
    // one pass on the next turn of the main run loop.
    private func scheduleReconcile() {
        guard !reconcileScheduled else { return }
        reconcileScheduled = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.reconcileScheduled = false
            self.reconcile()
        }
    }

    private func reconcile() {
        let atConsole = SystemQueries.isThisSessionAtConsole
        // Outside the console the agent needs no display events, so it keeps out of WindowServer's
        // wait for the observers of each change.
        if atConsole != observingDisplays {
            observingDisplays = atConsole
            if atConsole {
                displays.start()
                Log.agent.notice("Observing display changes at the console")
            } else {
                displays.stop()
                Log.agent.notice("Not observing display changes outside the console")
            }
        }
        let online = SystemQueries.onlineDisplays()
        let wanted = CoordinatorPolicy.decide(
            atConsole: atConsole, displays: online, ownIDs: virtual.ids,
            settings: settings.settings, virtualDisplaysAvailable: available)
        if wanted != lastWanted {
            Log.agent.notice("Wanted: \(wanted.description, privacy: .public)")
            lastWanted = wanted
        }
        let (desired, timer) = settling.filter(wanted)
        switch timer {
        case .arm: armSettleTimer()
        case .cancel:
            Log.agent.notice("The monitor came back")
            settleTimer?.cancel()
            settleTimer = nil
        case nil: break
        }
        let mainIsVirtual = virtual.mainID.map { $0 == CGMainDisplayID() } ?? false
        handle(
            .observed(
                AgentObservation(
                    desired: desired, allActive: virtual.allActive(among: Set(online.map(\.id))),
                    mainIsVirtual: mainIsVirtual)))
    }

    private func handle(_ event: AgentEvent) {
        for action in AgentReducer.step(&state, event) {
            perform(action)
        }
    }

    private func perform(_ action: AgentAction) {
        switch action {
        case .create(let specs):
            handle(.created(virtual.create(specs)))
            scheduleReconcile()
        case .configureAsMain:
            let result = virtual.configureAsMain()
            if result == .success {
                Log.agent.notice("The virtual displays are the main displays")
            } else {
                Log.agent.error("Making the virtual displays main failed: \(result.rawValue)")
            }
        case .makeMain(let monitor):
            let result = virtual.makeMain(monitor)
            if result != .success {
                Log.agent.error("Making the monitor main failed: \(result.rawValue)")
            }
        case .release:
            virtual.release()
        case .armDeadline:
            armActivationDeadline()
        case .cancelDeadline:
            activationDeadline?.cancel()
            activationDeadline = nil
        }
    }

    private func armSettleTimer() {
        Log.agent.notice("Waiting for the monitor to stay away")
        settleTimer?.cancel()
        settleTimer = Task { [weak self] in
            try? await Task.sleep(for: MonitorSettling.delay)
            guard !Task.isCancelled, let self else { return }
            self.settleTimer = nil
            self.settling.expire()
            self.reconcile()
        }
    }

    // A fresh look first, so that displays which came online while the pass that would notice it
    // was still queued are not given up.
    private func armActivationDeadline() {
        activationDeadline?.cancel()
        activationDeadline = Task { [weak self] in
            try? await Task.sleep(for: Self.activationTimeout)
            guard !Task.isCancelled, let self else { return }
            self.activationDeadline = nil
            self.reconcile()
            guard self.state.waitingForActivation else { return }
            Log.agent.error("The virtual displays did not come online; giving them up")
            self.handle(.deadlineExpired)
        }
    }
}
