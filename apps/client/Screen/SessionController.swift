import AppKit
import CueCore
import Observation

// What a session connects to: an account of a favourite Mac as it was when Connect was clicked.
struct SessionTarget {
    let request: ConnectRequest
    let kind: SessionKind
    let display: DisplayChoice
    let locksOnDisconnect: Bool
    let bonjourName: String?
    let hardwareAddress: MACAddress?
    let wakeNetwork: IPv4Network?
    let pinnedKey: [UInt8]?
    let frames: [WindowRole: SavedFrame]
}

// The session of one account: its connection to the Mac, the windows of the Mac's displays, and
// what the main window shows of it. The app model owns one per account that was connected.
@Observable
final class SessionController: Identifiable {
    enum Phase: Equatable {
        case idle
        case waking
        case connecting
        case loggingIn
        case awaitingApproval
        case reconnecting
        case streaming
        case notResponding
        case locking
        case ended(SessionEnd)
    }

    struct KeyPrompt: Identifiable, Equatable {
        let id = UUID()
        let address: String
        let fingerprint: String
    }

    let id: UUID
    let macID: UUID
    private(set) var phase: Phase = .idle
    private(set) var macName: String?
    private(set) var keyPrompt: KeyPrompt?
    // A problem on this Mac rather than with the connection.
    private(set) var notice: String?
    private(set) var quality: QualityChoice = .adaptive
    private(set) var canSwitchDisplay = false
    private(set) var showsSecond = false
    // The password came from the Keychain, so the Mac's refusal asks for another one.
    private(set) var usedSavedPassword = false

    var isActive: Bool {
        switch phase {
        case .idle, .ended: false
        default: true
        }
    }

    @ObservationIgnored private weak var model: AppModel?
    @ObservationIgnored private var target: SessionTarget?
    @ObservationIgnored private var password: [UInt8] = []
    @ObservationIgnored private var savesPassword = false
    @ObservationIgnored private var loggedIn = false
    @ObservationIgnored private var started = false
    @ObservationIgnored private var wakeRetry: WakeRetry?
    @ObservationIgnored private var resolver: BonjourResolver?
    @ObservationIgnored private var session: CoreSession?
    @ObservationIgnored private var input: SessionInput?
    @ObservationIgnored private var clipboard: SessionClipboard?
    @ObservationIgnored private var trustedKey: [UInt8]?
    @ObservationIgnored private var displayRequest = DisplayRequest.main
    // The display the user switched a single window to.
    @ObservationIgnored private var singleRole: WindowRole?
    @ObservationIgnored private var layout: RemoteLayout?
    @ObservationIgnored private var serverSize = CGSize.zero
    @ObservationIgnored private var generation = 0
    @ObservationIgnored private var picture = FramePicture()
    @ObservationIgnored private var windows: [WindowRole: SessionWindow] = [:]
    @ObservationIgnored private var frames: [WindowRole: SavedFrame] = [:]
    @ObservationIgnored private var cursor: NSCursor = .arrow
    @ObservationIgnored private var cursorHidden = false
    @ObservationIgnored private var secureInput = false
    @ObservationIgnored private var paused = false
    @ObservationIgnored private var screenObserver: NSObjectProtocol?
    @ObservationIgnored private var lockDeadline: DispatchWorkItem?
    @ObservationIgnored private var lockWatch: LockScreenWatch?
    // Whether the windows a lock closed were showing, for the end that follows.
    @ObservationIgnored private var hadWindowsBeforeLock = false

    // The pseudo display of a Mac that sent no layout: its whole framebuffer.
    private static let wholeFramebuffer = UInt32.max

    init(account: UUID, mac: UUID, model: AppModel) {
        id = account
        macID = mac
        self.model = model
    }

    func show(problem: String?) {
        notice = problem
    }

    // The password is overwritten here; the controller keeps its own copy only until the Mac
    // accepts it, for the attempts while the Mac wakes and for the Keychain.
    func start(
        _ target: SessionTarget, password: inout [UInt8], quality: QualityChoice,
        fromKeychain: Bool, savesPassword: Bool
    ) {
        defer { password.withUnsafeMutableBufferPointer { $0.update(repeating: 0) } }
        guard !isActive, let model else { return }
        notice = nil
        if let failure = model.rendererFailure {
            notice = failure.message
            return
        }
        self.target = target
        self.password = password
        self.quality = quality
        self.savesPassword = savesPassword
        usedSavedPassword = fromKeychain
        loggedIn = false
        singleRole = nil
        frames = target.frames
        wakeRetry =
            wake()
            ? WakeRetry(started: ProcessInfo.processInfo.systemUptime, host: target.request.host)
            : nil
        observeScreens()
        open()
    }

    // Both ways at once, alongside the connection: a magic packet to the Mac's hardware
    // address, on the network where it was learned only, and a Bonjour resolution of its
    // service on the interface where Bonjour finds it, which a sleep proxy answers by waking it.
    // Neither waits for an answer. Returns whether either went, so that a failed connection is
    // worth trying again.
    @discardableResult
    private func wake() -> Bool {
        guard let target else { return false }
        var woke = false
        if let address = target.hardwareAddress, let network = target.wakeNetwork,
            LocalNetwork.canWake(on: network)
        {
            woke = true
            DispatchQueue.global(qos: .userInitiated).async {
                LocalNetwork.sendWakeOnLAN(to: address, on: network)
            }
        }
        if let name = target.bonjourName {
            woke = true
            if resolver == nil {
                resolveToWake(name)
            }
        }
        return woke
    }

    // First where Bonjour finds the Mac, then with the wake on that interface.
    private func resolveToWake(_ name: String, on interface: UInt32? = nil) {
        resolver = BonjourResolver(
            name: name, interface: interface ?? 0, wakes: interface != nil
        ) { [weak self] found in
            guard let self else { return }
            resolver = nil
            if interface == nil, let found {
                resolveToWake(name, on: found.interface)
            } else if found != nil {
                Log.wake.debug("Bonjour resolved the Mac.")
            }
        }
    }

    private func open() {
        guard let target else { return }
        if let failure = model?.rendererFailure {
            finish(.disconnected)
            notice = failure.message
            return
        }
        generation += 1
        let generation = generation
        displayRequest = DisplayPlan.request(mode, displays: [])
        let sharesClipboard = ClipboardHub.isEnabled
        let options = CoreSession.Options(
            request: target.request, kind: target.kind, quality: quality,
            display: displayRequest, pinnedKey: target.pinnedKey,
            watchesPasteboard: sharesClipboard)
        var secret = password
        let watch = LockScreenWatch()
        let session = CoreSession(options, password: &secret) { [weak self] event in
            switch event {
            case .layout(let layout):
                watch.layoutArrived(
                    lockScreen: layout.isLockScreen, offConsole: layout.isOffConsole)
            case .ended: watch.connectionEnded()
            default: break
            }
            // Events of a connection that ended may still wait on the main queue; they carry
            // its number.
            DispatchQueue.main.async { [weak self] in
                MainActor.assumeIsolated { self?.handle(event, of: generation) }
            }
        }
        guard let session, let model else {
            finish(.failed(code: CueEnd.invalidInput.rawValue))
            return
        }
        self.session = session
        lockWatch = watch
        input = SessionInput(session: session)
        clipboard = SessionClipboard(
            id: id, session: session, hub: model.clipboard, enabled: sharesClipboard)
        started = false
        trustedKey = nil
        layout = nil
        picture = FramePicture()
        paused = false
        macName = nil
        serverSize = .zero
        cursor = .arrow
        cursorHidden = false
        secureInput = false
        phase = (wakeRetry?.attempts ?? 1) > 1 ? .waking : .connecting
    }

    var locksOnDisconnect: Bool {
        isActive && target?.locksOnDisconnect == true
    }

    // The core may take a while to notice, while it opens a connection; the window does not
    // wait, and the end the core reports later is not delivered once its client is freed. An
    // account that locks the Mac's screen sends the shortcut first and waits a moment for the
    // lock screen; without it, the user is told that the screen may be unlocked.
    func disconnect() {
        guard startLocking(flushes: true) else { return }
        let deadline = DispatchWorkItem { [weak self] in
            Log.session.notice("The Mac did not show its lock screen in time.")
            self?.finishUnlocked()
        }
        lockDeadline = deadline
        DispatchQueue.main.asyncAfter(deadline: .now() + ScreenLock.wait, execute: deadline)
    }

    // Before this Mac sleeps the main thread waits in `group` itself, which the core's thread
    // leaves when the lock screen shows: the main queue stands still meanwhile. Nothing else
    // waits, so that sleep is held off for `ScreenLock.sleepWait` at most.
    func lockBeforeSleep(joining group: DispatchGroup) {
        guard startLocking(flushes: false) else { return }
        lockWatch?.join(group)
    }

    func sleepWaitEnded() {
        guard phase == .locking else { return }
        if lockWatch?.settle() == true {
            finish(.disconnected)
        } else {
            Log.session.notice("The Mac did not show its lock screen before this Mac slept.")
            finishUnlocked()
        }
    }

    // Returns whether the session waits for the lock screen; otherwise it has ended.
    private func startLocking(flushes: Bool) -> Bool {
        guard isActive, phase != .locking else { return false }
        guard target?.locksOnDisconnect == true, loggedIn, let input,
            phase == .streaming || phase == .notResponding, layout?.isLockScreen != true
        else {
            if input?.restoreMacSource() == true, flushes {
                session?.flushInput(timeout: LayoutSync.restoreWait)
            }
            finish(.disconnected)
            return false
        }
        Log.session.info("Locking the Mac's screen before disconnecting.")
        phase = .locking
        hadWindowsBeforeLock = !windows.isEmpty
        closeWindows()
        // A paused Mac would not send the layout that shows its lock screen.
        if paused {
            paused = false
            session?.resume()
        }
        lockWatch?.lockRequested()
        input.lockScreen()
        // After the shortcut, which the Mac reads by the local layout.
        _ = input.restoreMacSource()
        return true
    }

    func keyForgotten() {
        if case .ended(.keyChanged) = phase {
            phase = .idle
        }
    }

    func answerKeyPrompt(trust: Bool) {
        guard keyPrompt != nil else { return }
        keyPrompt = nil
        session?.trustKey(trust)
    }

    func setQuality(_ quality: QualityChoice) {
        guard quality != self.quality else { return }
        self.quality = quality
        session?.setQuality(quality)
    }

    func switchDisplay() {
        guard case .single(let role) = mode else { return }
        singleRole = role == .main ? .second : .main
        updateRequest()
        arrangeWindows()
    }

    func showWindows() {
        for window in windows.values {
            window.window.makeKeyAndOrderFront(nil)
        }
    }

    var hasWindows: Bool { !windows.isEmpty }

    // Metal became ready, or failed, after the session started.
    func rendererChanged() {
        guard session != nil else { return }
        if let failure = model?.rendererFailure {
            finish(.disconnected)
            notice = failure.message
        } else {
            arrangeWindows()
        }
    }

    private var mode: DisplayMode {
        let base = DisplayPlan.mode(
            localScreens: NSScreen.screens.count, choice: target?.display ?? .automatic)
        if case .single(let role) = base {
            return .single(singleRole ?? role)
        }
        return base
    }

    private func handle(_ event: CoreEvent, of generation: Int) {
        guard session != nil, generation == self.generation else { return }
        switch event {
        case .state(let state):
            stateChanged(state)
        case .serverKey(let key):
            trustedKey = key
            keyPrompt = KeyPrompt(
                address: target.map {
                    ConnectRequest.address(host: $0.request.host, port: $0.request.port)
                } ?? "",
                fingerprint: KnownServers.fingerprint(key))
            model?.keyPromptAppeared()
        case .session(let name, let key, let size):
            macName = name
            serverSize = size
            if let trustedKey, trustedKey == key, let request = target?.request {
                model?.pin(key, macID: macID, reachedAt: request.host, port: request.port)
            }
        case .layout(let layout):
            self.layout = layout
            if phase == .locking {
                if lockWatch?.isShown == true {
                    session?.flushInput(timeout: LayoutSync.restoreWait)
                    finish(.disconnected)
                }
                return
            }
            updateRequest()
            arrangeWindows()
        case .frameReady(let interval):
            picture.setPending(interval)
            // A Mac without a layout may still change its size, which the last picture shows.
            if layout == nil, picture.size != .zero, picture.size != serverSize {
                serverSize = picture.size
                arrangeWindows()
            } else if windows.isEmpty, layout == nil {
                arrangeWindows()
            }
            for window in windows.values {
                window.view.setNeedsRender()
            }
        case .cursor(let image):
            if let cursor = Self.cursor(image) {
                self.cursor = cursor
                applyCursor()
            }
        case .status(let status):
            switch status {
            case .pointerHidden:
                cursorHidden = true
                applyCursor()
            case .pointerShown:
                cursorHidden = false
                applyCursor()
            default:
                clipboard?.status(status)
            }
        case .keyboard(let source, let secure):
            input?.macSourceChanged(source)
            secureInput = secure
            for window in windows.values {
                window.showSecureInput(secure)
            }
        case .pasteboard(let contents):
            clipboard?.received(contents)
        case .ended(let code, let message):
            Log.session.notice("The session ended: \(message, privacy: .public) (\(code))")
            ended(SessionEnd(code: code))
        }
    }

    private func stateChanged(_ state: CueState) {
        switch state {
        case .awaitingApproval, .reconnecting, .streaming, .notResponding:
            acceptLogin()
        default:
            break
        }
        if state == .streaming, !started {
            started = true
            input?.sessionStarted()
            learnHardwareAddress()
        }
        guard phase != .locking else { return }
        phase =
            switch state {
            case .connecting: phase == .waking ? .waking : .connecting
            case .loggingIn: .loggingIn
            case .awaitingApproval: .awaitingApproval
            case .reconnecting: .reconnecting
            case .notResponding: .notResponding
            default: .streaming
            }
    }

    // The Mac accepted the password: it goes to the Keychain if the user asked, and from memory.
    private func acceptLogin() {
        guard !loggedIn else { return }
        loggedIn = true
        wakeRetry = nil
        resolver?.cancel()
        resolver = nil
        if savesPassword, let request = target?.request {
            model?.savePassword(
                password,
                key: PasswordKey(
                    account: id, host: request.host, port: request.port, user: request.user))
        }
        forgetPassword()
    }

    private func ended(_ reason: SessionEnd) {
        if phase == .locking {
            Log.session.notice("The connection ended before the Mac showed its lock screen.")
            finishUnlocked()
            return
        }
        if !loggedIn, var retry = wakeRetry,
            let delay = retry.retry(after: reason, at: ProcessInfo.processInfo.systemUptime)
        {
            wakeRetry = retry
            Log.wake.info("The Mac did not answer; trying again while it wakes.")
            closeConnection()
            phase = .waking
            wake()
            let generation = generation
            DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
                guard let self, self.generation == generation, self.phase == .waking else {
                    return
                }
                self.open()
            }
            return
        }
        finish(reason)
    }

    private func learnHardwareAddress() {
        guard let request = target?.request else { return }
        let macID = macID
        DispatchQueue.global(qos: .utility).async { [weak self] in
            guard
                let (address, network) = LocalNetwork.hardwareAddress(
                    host: request.host, port: request.port)
            else { return }
            DispatchQueue.main.async { [weak self] in
                MainActor.assumeIsolated {
                    self?.model?.learn(
                        address, on: network, macID: macID, reachedAt: request.host,
                        port: request.port)
                }
            }
        }
    }

    private func finishUnlocked() {
        finish(.disconnected)
        notice = String(localized: "The Mac's screen may not be locked.")
    }

    private func finish(_ reason: SessionEnd) {
        let hadWindows = phase == .locking ? hadWindowsBeforeLock : !windows.isEmpty
        closeWindows()
        closeConnection()
        resolver?.cancel()
        resolver = nil
        wakeRetry = nil
        forgetPassword()
        if let screenObserver {
            NotificationCenter.default.removeObserver(screenObserver)
        }
        screenObserver = nil
        phase = .ended(reason)
        model?.sessionEnded(self, reason: reason, hadWindows: hadWindows)
    }

    private func closeConnection() {
        generation += 1
        lockDeadline?.cancel()
        lockDeadline = nil
        keyPrompt = nil
        // The connection first: it ends a wait for the Mac's clipboard before the offer goes.
        session?.close()
        session = nil
        lockWatch = nil
        clipboard?.close()
        clipboard = nil
        input?.close()
        input = nil
    }

    private func forgetPassword() {
        password.withUnsafeMutableBufferPointer { $0.update(repeating: 0) }
        password = []
    }

    private func closeWindows() {
        rememberFrames()
        for window in windows.values {
            window.close()
        }
        windows.removeAll()
        canSwitchDisplay = false
        showsSecond = false
    }

    private func rememberFrames() {
        for (role, window) in windows {
            frames[role] = window.savedFrame
        }
        model?.remember(frames, account: id)
    }

    // Monitors connected or disconnected change how many of the Mac's displays are shown.
    private func observeScreens() {
        guard screenObserver == nil else { return }
        screenObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.didChangeScreenParametersNotification, object: nil,
            queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.screensChanged() }
        }
    }

    private func screensChanged() {
        guard session != nil, phase != .locking else { return }
        if mode == .both {
            singleRole = nil
        }
        updateRequest()
        arrangeWindows()
    }

    private func updateRequest() {
        let wanted = DisplayPlan.request(mode, displays: layout?.displays ?? [])
        if wanted != displayRequest {
            displayRequest = wanted
            session?.select(wanted)
        }
    }

    private func arrangeWindows() {
        guard let session, let input, let renderer = model?.renderer, phase != .locking else {
            return
        }
        let screens = NSScreen.screens
        let local = screens.enumerated().map { index, screen in
            LocalScreen(id: index, size: screen.visibleFrame.size, isMain: index == 0)
        }
        let mode = self.mode
        var shown = DisplayPlan.shown(layout?.displays ?? [], mode: mode)
        if layout == nil {
            // Without a layout the picture keeps the size ServerInit gave.
            let size = serverSize
            guard size.width > 0, size.height > 0 else { return }
            let scale = screens.first?.backingScaleFactor ?? 2
            shown = [
                RemoteDisplay(
                    id: Self.wholeFramebuffer, isMain: true,
                    points: CGRect(
                        origin: .zero,
                        size: CGSize(width: size.width / scale, height: size.height / scale)),
                    framebuffer: CGRect(origin: .zero, size: size))
            ]
        }
        var placed: [WindowRole: (display: RemoteDisplay, screen: Int)] = [:]
        for placement in DisplayPlan.place(shown, on: local) {
            guard let display = shown.first(where: { $0.id == placement.display }) else { continue }
            placed[DisplayPlan.role(of: display, mode: mode)] = (display, placement.screen)
        }
        for (role, window) in windows where placed[role] == nil {
            frames[role] = window.savedFrame
            window.close()
            windows[role] = nil
        }
        let multiple = (layout?.displays.count ?? 0) > 1
        for (role, place) in placed.sorted(by: { $0.key == .second && $1.key == .main }) {
            let display = place.display
            let title = title(for: display, multiple: multiple)
            if let window = windows[role] {
                window.view.source = display.framebuffer
                window.resize(points: display.points.size)
                window.title = title
                continue
            }
            let view = RemoteDisplayView(
                picture: picture, session: session, input: input, renderer: renderer,
                source: display.framebuffer)
            view.cursor = cursorHidden ? Self.hiddenCursor : cursor
            let window = SessionWindow(
                role: role, title: title, view: view, points: display.points.size,
                screen: screens.indices.contains(place.screen) ? screens[place.screen] : nil,
                saved: frames[role], hooks: hooks(for: role))
            windows[role] = window
            window.showSecureInput(secureInput)
            window.show()
        }
        if case .single(let role) = mode {
            canSwitchDisplay = multiple
            showsSecond = role == .second
        } else {
            canSwitchDisplay = false
            showsSecond = false
        }
        windows[.main]?.showDisplaySwitch(canSwitchDisplay, showsSecond: showsSecond)
    }

    private func hooks(for role: WindowRole) -> SessionWindow.Hooks {
        SessionWindow.Hooks(
            visibilityChanged: { [weak self] in self?.visibilityChanged() },
            closed: { [weak self] in
                // After the window has closed, not inside its own close.
                DispatchQueue.main.async { [weak self] in
                    MainActor.assumeIsolated { self?.disconnect() }
                }
            },
            keyChanged: { [weak self] key in
                guard let self else { return }
                if key {
                    clipboard?.windowBecameKey()
                }
                model?.keyChanged(self, key: key)
            },
            frameChanged: { [weak self] frame in self?.frames[role] = frame },
            switchDisplay: { [weak self] in self?.switchDisplay() })
    }

    private func title(for display: RemoteDisplay, multiple: Bool) -> String {
        let name = macName ?? target?.request.host ?? ""
        guard multiple else { return name }
        return display.isMain
            ? String(localized: "\(name) – Main Display")
            : String(localized: "\(name) – Second Display")
    }

    // The Mac stops sending while no window of the session can be seen.
    private func visibilityChanged() {
        let hidden = !windows.isEmpty && !windows.values.contains(where: \.isVisible)
        guard hidden != paused else { return }
        paused = hidden
        if hidden {
            session?.pause()
        } else {
            session?.resume()
        }
    }

    private func applyCursor() {
        for window in windows.values {
            window.view.cursor = cursorHidden ? Self.hiddenCursor : cursor
        }
    }

    private static let hiddenCursor: NSCursor = {
        let clear = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: 1, pixelsHigh: 1, bitsPerSample: 8,
            samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
            bytesPerRow: 4, bitsPerPixel: 32)
        let image = NSImage(size: NSSize(width: 1, height: 1))
        if let clear {
            clear.bitmapData?.update(repeating: 0, count: 4)
            image.addRepresentation(clear)
        }
        return NSCursor(image: image, hotSpot: .zero)
    }()

    // The Mac's shapes are in points at any density, a pixel to a point, with straight alpha.
    private static func cursor(_ image: CursorImage) -> NSCursor? {
        guard image.width > 0, image.height > 0,
            let provider = CGDataProvider(data: image.bgra as CFData),
            let space = CGColorSpace(name: CGColorSpace.sRGB),
            let cgImage = CGImage(
                width: image.width, height: image.height, bitsPerComponent: 8,
                bitsPerPixel: 32, bytesPerRow: image.width * 4, space: space,
                bitmapInfo: CGBitmapInfo(
                    rawValue: CGImageAlphaInfo.first.rawValue
                        | CGBitmapInfo.byteOrder32Little.rawValue),
                provider: provider, decode: nil, shouldInterpolate: false,
                intent: .defaultIntent)
        else { return nil }
        let nsImage = NSImage(
            cgImage: cgImage, size: NSSize(width: image.width, height: image.height))
        return NSCursor(image: nsImage, hotSpot: image.hotspot)
    }
}
