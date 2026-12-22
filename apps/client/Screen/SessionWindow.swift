import AppKit

// The window of one remote display: it opens in full screen on the local screen it was placed on,
// and F1 toggles full screen. Outside it, its content is the display's size in points, where the
// user left it last time on that screen.
final class SessionWindow: NSObject, NSWindowDelegate {
    struct Hooks {
        let visibilityChanged: () -> Void
        let closed: () -> Void
        let keyChanged: (Bool) -> Void
        let frameChanged: (SavedFrame) -> Void
        let switchDisplay: () -> Void
    }

    let role: WindowRole
    let window: NSWindow
    let view: RemoteDisplayView
    private let hooks: Hooks
    private var closing = false
    private var points = CGSize.zero
    private var pendingPoints: CGSize?
    private var lock: NSTitlebarAccessoryViewController?
    private var switcher: (accessory: NSTitlebarAccessoryViewController, button: NSButton)?
    // The frame outside full screen, which the window returns to.
    private var windowedFrame: NSRect
    private var opensInFullScreen = true
    private var changingFullScreen = false

    init(
        role: WindowRole, title: String, view: RemoteDisplayView, points: CGSize,
        screen: NSScreen?, saved: SavedFrame?, hooks: Hooks
    ) {
        self.role = role
        self.view = view
        self.hooks = hooks
        let visible = screen?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
        let size = WindowGeometry.contentSize(
            points: points, available: Self.contentArea(of: visible))
        window = NSWindow(
            contentRect: NSRect(origin: .zero, size: size), styleMask: Self.style,
            backing: .buffered, defer: false)
        windowedFrame = window.frame
        super.init()
        window.title = title
        window.isReleasedWhenClosed = false
        window.backgroundColor = .black
        window.collectionBehavior = [.fullScreenPrimary]
        window.contentView = view
        window.delegate = self
        window.tabbingMode = .disallowed
        resize(points: points)
        // Full screen goes to the screen the window is on.
        let screens = screen.map { [$0.visibleFrame] } ?? NSScreen.screens.map(\.visibleFrame)
        if let saved, let frame = Self.restored(saved, points: points, on: screens) {
            window.setFrame(frame, display: false)
        } else {
            window.setFrameOrigin(WindowGeometry.centred(window.frame.size, in: visible))
        }
        windowedFrame = window.frame
    }

    // A frame the user left, if it still fits one of the screens and the display kept its shape.
    private static func restored(_ saved: SavedFrame, points: CGSize, on screens: [NSRect])
        -> NSRect?
    {
        guard points.width > 0, points.height > 0,
            let frame = WindowGeometry.restored(saved.frame, visibleFrames: screens)
        else { return nil }
        let content = NSWindow.contentRect(forFrameRect: frame, styleMask: style).size
        guard content.height > 0,
            abs(content.width / content.height - points.width / points.height) < 0.02
        else { return nil }
        return frame
    }

    var title: String {
        get { window.title }
        set { window.title = newValue }
    }

    private static let style: NSWindow.StyleMask = [
        .titled, .closable, .miniaturizable, .resizable,
    ]

    // What a screen's visible frame leaves for the content below the title bar.
    private static func contentArea(of visible: NSRect) -> CGSize {
        NSWindow.contentRect(forFrameRect: visible, styleMask: style).size
    }

    var isVisible: Bool {
        window.occlusionState.contains(.visible)
    }

    var isFullScreen: Bool {
        window.styleMask.contains(.fullScreen)
    }

    // A lock in the title bar while the keys go to a password field on the Mac, which takes
    // them as secure input.
    func showSecureInput(_ secure: Bool) {
        guard secure != (lock != nil) else { return }
        if let lock {
            lock.removeFromParent()
            self.lock = nil
            return
        }
        let label = String(localized: "Keys go to a password field on the Mac.")
        guard let image = NSImage(systemSymbolName: "lock.fill", accessibilityDescription: label)
        else { return }
        let view = NSImageView(image: image)
        view.contentTintColor = .secondaryLabelColor
        view.toolTip = label
        view.frame = NSRect(x: 0, y: 0, width: 28, height: 16)
        let accessory = NSTitlebarAccessoryViewController()
        accessory.view = view
        accessory.layoutAttribute = .trailing
        window.addTitlebarAccessoryViewController(accessory)
        lock = accessory
    }

    // With one window, a button in its title bar switches between the Mac's displays.
    func showDisplaySwitch(_ visible: Bool, showsSecond: Bool) {
        guard visible else {
            switcher?.accessory.removeFromParent()
            switcher = nil
            return
        }
        let label =
            showsSecond
            ? String(localized: "Show the Main Display")
            : String(localized: "Show the Second Display")
        if switcher == nil,
            let image = NSImage(
                systemSymbolName: "rectangle.2.swap", accessibilityDescription: label)
        {
            let button = NSButton(
                image: image, target: self, action: #selector(switchDisplay(_:)))
            button.isBordered = false
            button.frame = NSRect(x: 0, y: 0, width: 32, height: 16)
            let accessory = NSTitlebarAccessoryViewController()
            accessory.view = button
            accessory.layoutAttribute = .trailing
            window.addTitlebarAccessoryViewController(accessory)
            switcher = (accessory, button)
        }
        switcher?.button.toolTip = label
        switcher?.button.setAccessibilityLabel(label)
    }

    @objc private func switchDisplay(_ sender: Any?) {
        hooks.switchDisplay()
    }

    func show() {
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(view)
        if opensInFullScreen {
            opensInFullScreen = false
            Self.waiting.append(self)
            Self.enterNext()
        }
    }

    // One window after another, so that windows on two monitors never ask for full screen while
    // another is on its way there; a request that starts no transition holds up no other.
    private static var waiting: [SessionWindow] = []
    private static weak var entering: SessionWindow?

    private static func enterNext() {
        while entering == nil, !waiting.isEmpty {
            let next = waiting.removeFirst()
            guard !next.closing, !next.isFullScreen else { continue }
            next.window.toggleFullScreen(nil)
            if next.changingFullScreen {
                entering = next
            }
        }
    }

    // The next one goes after AppKit's callback, and after the windows closing with this one.
    private func finishedEntering() {
        Self.waiting.removeAll { $0 === self }
        guard Self.entering === self else { return }
        Self.entering = nil
        DispatchQueue.main.async {
            MainActor.assumeIsolated { Self.enterNext() }
        }
    }

    var savedFrame: SavedFrame {
        SavedFrame(frame: windowedFrame)
    }

    // Resizing keeps the display's shape, so that the picture fills the window. A display that
    // changed its size gives the window its new size; otherwise the user's size stays.
    func resize(points: CGSize) {
        guard points.width > 0, points.height > 0 else { return }
        // In full screen the latest size waits for the window to leave it.
        if window.styleMask.contains(.fullScreen) {
            pendingPoints = points == self.points ? nil : points
            window.contentAspectRatio = points
            return
        }
        guard points != self.points else { return }
        window.contentAspectRatio = points
        let first = self.points == .zero
        self.points = points
        guard !first, let visible = window.screen?.visibleFrame else { return }
        window.setContentSize(
            WindowGeometry.contentSize(points: points, available: Self.contentArea(of: visible)))
        window.setFrameOrigin(WindowGeometry.clamped(window.frame, in: visible))
    }

    func close() {
        closing = true
        view.stop()
        window.close()
    }

    func windowDidBecomeKey(_ notification: Notification) {
        InputCapture.shared.windowBecameKey(self)
        hooks.keyChanged(true)
    }

    func windowDidMove(_ notification: Notification) {
        recordFrame()
    }

    func windowDidResize(_ notification: Notification) {
        recordFrame()
    }

    private func recordFrame() {
        guard !changingFullScreen, !isFullScreen else { return }
        windowedFrame = window.frame
        hooks.frameChanged(savedFrame)
    }

    func windowWillEnterFullScreen(_ notification: Notification) {
        changingFullScreen = true
    }

    func windowWillExitFullScreen(_ notification: Notification) {
        changingFullScreen = true
    }

    // Keys and buttons still down when the window stops receiving them would stay down on the
    // Mac.
    func windowDidResignKey(_ notification: Notification) {
        view.input.releaseAll()
        InputCapture.shared.windowResignedKey(self)
        hooks.keyChanged(false)
    }

    func windowDidEnterFullScreen(_ notification: Notification) {
        changingFullScreen = false
        finishedEntering()
        view.setNeedsRender()
        InputCapture.shared.windowChangedFullScreen()
        hooks.frameChanged(savedFrame)
    }

    func windowDidFailToEnterFullScreen(_ window: NSWindow) {
        changingFullScreen = false
        finishedEntering()
    }

    func windowDidFailToExitFullScreen(_ window: NSWindow) {
        changingFullScreen = false
    }

    func windowDidExitFullScreen(_ notification: Notification) {
        changingFullScreen = false
        view.setNeedsRender()
        InputCapture.shared.windowChangedFullScreen()
        hooks.frameChanged(savedFrame)
        if let pending = pendingPoints {
            pendingPoints = nil
            resize(points: pending)
        }
    }

    func windowDidChangeOcclusionState(_ notification: Notification) {
        hooks.visibilityChanged()
    }

    func windowWillClose(_ notification: Notification) {
        finishedEntering()
        view.input.endGesture()
        InputCapture.shared.windowResignedKey(self)
        if window.isKeyWindow {
            hooks.keyChanged(false)
        }
        view.stop()
        if !closing {
            hooks.closed()
        }
    }
}
