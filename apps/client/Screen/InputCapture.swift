import AppKit
import ApplicationServices
import IOKit.hid
import Observation

// What the session takes from this Mac while one of its windows is key in the active app: the
// system's shortcuts always, and the trackpad's Mission Control and space-switching swipes in
// full screen when the user turned them on and allowed Accessibility. Everything is given back
// as soon as no session window is key, and while this Mac sleeps, its screens sleep or its user's
// session is switched away from.
@Observable
final class InputCapture {
    static let shared = InputCapture()
    static let gesturesKey = "SendsDockGestures"
    private static let naturalScrollingKey = "com.apple.swipescrolldirection"

    private enum Pause: Hashable {
        case sleep
        case screens
        case session
    }

    private(set) var shortcutsStayLocal = false
    private(set) var tapProblem: GestureTapProblem?

    @ObservationIgnored private weak var keyWindow: SessionWindow?
    @ObservationIgnored private var tap: DockGestureTap?
    @ObservationIgnored private var tapFailed = false
    // The window of a failed attempt at the tap, which is tried again only for another window,
    // once it was not wanted for a while, or when the permission may have changed.
    @ObservationIgnored private var tapAttempt: ObjectIdentifier?
    @ObservationIgnored private var wasTrusted = false
    @ObservationIgnored private var untrustedWhileRunning = false
    @ObservationIgnored private var observers: [(NotificationCenter, NSObjectProtocol)] = []
    @ObservationIgnored private var pauses: Set<Pause> = []

    private var gesturesEnabled: Bool {
        UserDefaults.standard.bool(forKey: Self.gesturesKey)
    }

    func start() {
        let local = NotificationCenter.default
        observe(local, NSApplication.didBecomeActiveNotification) { [weak self] in
            self?.retryTap()
        }
        observe(local, NSApplication.didResignActiveNotification)
        observe(local, UserDefaults.didChangeNotification)
        let workspace = NSWorkspace.shared.notificationCenter
        let pauses: [(Pause, Notification.Name, Notification.Name)] = [
            (.sleep, NSWorkspace.willSleepNotification, NSWorkspace.didWakeNotification),
            (
                .screens, NSWorkspace.screensDidSleepNotification,
                NSWorkspace.screensDidWakeNotification
            ),
            (
                .session, NSWorkspace.sessionDidResignActiveNotification,
                NSWorkspace.sessionDidBecomeActiveNotification
            ),
        ]
        for (pause, begins, ends) in pauses {
            observe(workspace, begins) { [weak self] in self?.pause(pause) }
            observe(workspace, ends) { [weak self] in _ = self?.pauses.remove(pause) }
        }
        observe(
            DistributedNotificationCenter.default(),
            Notification.Name("com.apple.accessibility.api")
        ) { [weak self] in
            // Posted before the new state of the permission may be read: it is read once more
            // on the next turn of the run loop, and again when the user comes back to the app.
            self?.retryTap()
            DispatchQueue.main.async { [weak self] in
                MainActor.assumeIsolated { self?.update() }
            }
        }
        update()
    }

    // When the settings show the permission.
    func refresh() {
        update()
    }

    private(set) var relaunching = false

    // A new instance first, then this one quits, ending its sessions as quitting does.
    func relaunch() {
        guard !relaunching else { return }
        relaunching = true
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.createsNewApplicationInstance = true
        let bundle = Bundle.main.bundleURL
        NSWorkspace.shared.openApplication(at: bundle, configuration: configuration) { _, error in
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    if let error {
                        self.relaunching = false
                        Log.input.error(
                            "Cue Screen could not be opened again: \(Log.summary(error), privacy: .public)"
                        )
                    } else {
                        NSApp.terminate(nil)
                    }
                }
            }
        }
    }

    // When the app quits: the shortcuts and the swipes are this Mac's again.
    func stop() {
        for (center, observer) in observers {
            center.removeObserver(observer)
        }
        observers.removeAll()
        keyWindow = nil
        update()
    }

    func windowBecameKey(_ window: SessionWindow) {
        keyWindow = window
        update()
    }

    func windowResignedKey(_ window: SessionWindow) {
        if keyWindow === window {
            keyWindow = nil
        }
        update()
    }

    func windowChangedFullScreen() {
        update()
    }

    // Shows macOS's own prompt, which leads to System Settings, unless the app is trusted.
    func requestAccessibility() {
        // The value of kAXTrustedCheckOptionPrompt, a global Swift cannot read safely.
        _ = AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": true] as CFDictionary)
        update()
    }

    // `first` runs before the capture is updated.
    private func observe(
        _ center: NotificationCenter, _ name: Notification.Name,
        first: (@MainActor () -> Void)? = nil
    ) {
        let observer = center.addObserver(forName: name, object: nil, queue: .main) {
            [weak self] _ in
            MainActor.assumeIsolated {
                first?()
                self?.update()
            }
        }
        observers.append((center, observer))
    }

    private func retryTap() {
        tapAttempt = nil
    }

    private func pause(_ pause: Pause) {
        pauses.insert(pause)
        keyWindow?.view.input.releaseAll()
    }

    private func update() {
        let window = NSApp.isActive && pauses.isEmpty ? keyWindow : nil
        if window != nil, !SystemShortcuts.isAvailable, !shortcutsStayLocal {
            Log.input.notice("The private switch of the system's shortcuts is missing.")
            shortcutsStayLocal = true
        }
        SystemShortcuts.hold(window != nil)
        let trusted = AXIsProcessTrusted()
        if trusted != wasTrusted {
            wasTrusted = trusted
            tapFailed = false
            retryTap()
        }
        if !trusted {
            untrustedWhileRunning = true
        }
        if !gesturesEnabled {
            tapFailed = false
        }
        let wantsTap = GestureTapPolicy.wantsTap(
            enabled: gesturesEnabled, trusted: trusted,
            keyWindowInFullScreen: window?.isFullScreen == true)
        let attempt = window.map(ObjectIdentifier.init)
        if !wantsTap {
            tap?.stop()
            tap = nil
            tapAttempt = nil
        } else if tap == nil, !tapFailed || tapAttempt != attempt {
            tapAttempt = attempt
            tap = DockGestureTap.start { direction in
                DispatchQueue.main.async {
                    MainActor.assumeIsolated { InputCapture.shared.swipe(direction) }
                }
            }
            if tap == nil, !tapFailed {
                Log.input.error("The event tap for the trackpad's swipes could not be created.")
            }
            tapFailed = tap == nil
        }
        let problem = GestureTapPolicy.problem(
            enabled: gesturesEnabled, trusted: trusted,
            inputMonitoringDenied: gesturesEnabled
                && IOHIDCheckAccess(kIOHIDRequestTypeListenEvent) == kIOHIDAccessTypeDenied,
            failed: tapFailed, grantedWhileRunning: untrustedWhileRunning)
        if problem != tapProblem {
            tapProblem = problem
        }
    }

    private func swipe(_ direction: DockSwipeDirection) {
        let natural =
            UserDefaults.standard.object(forKey: Self.naturalScrollingKey) as? Bool ?? true
        guard let keysym = direction.keysym(naturalScrolling: natural), NSApp.isActive,
            pauses.isEmpty, let keyWindow
        else { return }
        keyWindow.view.input.controlChord(keysym)
    }
}
