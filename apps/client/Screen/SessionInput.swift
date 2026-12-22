import AppKit
import Carbon.HIToolbox
import CueCore

// The keyboard, the pointer and the trackpad of one session, shared by its windows: what the Mac
// holds down, and what each local event sends it. Everything goes through the session's input
// queue, in the order it happened.
final class SessionInput {
    private let session: CoreSession
    private let layout = KeyLayout()
    private var keyboard = KeyboardState()
    private var buttons = PointerButtons()
    private var activationClicks = ActivationClicks()
    private var scroll = ScrollInput()
    private var lastPoint: FramebufferPoint?
    private var layoutSync = LayoutSync()
    private var observers: [(NotificationCenter, NSObjectProtocol)] = []

    init(session: CoreSession) {
        self.session = session
        observe(
            DistributedNotificationCenter.default(),
            Notification.Name(kTISNotifySelectedKeyboardInputSourceChanged as String)
        ) { $0.inputSourceChanged() }
        observe(NotificationCenter.default, NSApplication.willBecomeActiveNotification) {
            $0.activationClicks.appWillBecomeActive(at: ProcessInfo.processInfo.systemUptime)
        }
    }

    private func observe(
        _ center: NotificationCenter, _ name: Notification.Name,
        _ action: @escaping @MainActor (SessionInput) -> Void
    ) {
        let observer = center.addObserver(forName: name, object: nil, queue: .main) {
            [weak self] _ in
            MainActor.assumeIsolated {
                if let self { action(self) }
            }
        }
        observers.append((center, observer))
    }

    func close() {
        for (center, observer) in observers {
            center.removeObserver(observer)
        }
        observers.removeAll()
    }

    func sessionStarted() {
        send(layout: layoutSync.start(local: layout.sourceID))
    }

    func macSourceChanged(_ id: String) {
        layoutSync.macReported(id)
        if layoutSync.macDiffers(id) {
            Log.input.debug("The Mac uses the input source \(id, privacy: .public), not ours.")
        }
    }

    // Returns whether the request went to the input queue.
    func restoreMacSource() -> Bool {
        guard let id = layoutSync.end() else { return false }
        send(layout: id)
        return true
    }

    private func inputSourceChanged() {
        layout.refresh()
        keyboard.resetComposition()
        send(layout: layoutSync.localChanged(to: layout.sourceID))
    }

    private func send(layout id: String?) {
        guard let id else { return }
        Log.input.debug("Asking the Mac for the input source \(id, privacy: .public).")
        let bytes = Array(id.utf8)
        session.sendInput("Input source") { client in
            bytes.withUnsafeBufferPointer { bytes in
                cue_client_set_input_source(
                    client, CueBytes(data: bytes.baseAddress, len: bytes.count))
            }
        }
    }

    func keyDown(_ event: NSEvent) {
        send(
            keyboard.keyDown(
                event.keyCode, flags: Self.flags(event), isRepeat: event.isARepeat,
                translate: layout.translate))
    }

    func keyUp(_ event: NSEvent) {
        send(keyboard.keyUp(event.keyCode))
    }

    func flagsChanged(_ event: NSEvent) {
        send(keyboard.flagsChanged(Self.flags(event), keyCode: event.keyCode))
    }

    func controlChord(_ keysym: UInt32) {
        send(keyboard.chord(keysym, with: Keysym.controlLeft))
    }

    // Nothing stays down on the Mac once the window no longer receives the keys and the pointer.
    func releaseAll() {
        endGesture()
        let keys = keyboard.releaseAll()
        let clicks = buttons.releaseAll()
        if let point = lastPoint {
            for click in clicks {
                session.sendInput("Click") { client in CoreInput.click(client, point, click) }
            }
        }
        send(keys)
    }

    // Control-Command-Q on a clean keyboard, so that nothing else held turns it into another
    // shortcut.
    func lockScreen() {
        releaseAll()
        send(ScreenLock.keys)
    }

    func endGesture() {
        if let point = lastPoint {
            perform(scroll.endSeries(at: point))
        }
    }

    private func send(_ events: [KeyEvent]) {
        guard !events.isEmpty else { return }
        session.sendInput("Key") { client in CoreInput.keys(client, events) }
    }

    private static func flags(_ event: NSEvent) -> ModifierFlags {
        ModifierFlags(rawValue: event.modifierFlags.rawValue)
    }

    func move(to point: FramebufferPoint) {
        lastPoint = point
        session.sendMove(PointerMove(point: point, buttons: buttons.mask))
    }

    // Control-click is a left click with Control held, which the Mac reads as its own.
    func press(_ button: PointerButton, at point: FramebufferPoint, clickCount: Int, event: NSEvent)
    {
        guard
            !activationClicks.dropsPress(
                button, at: event.timestamp, appActive: NSApp.isActive)
        else { return }
        send(keyboard.syncModifiers(Self.flags(event)))
        lastPoint = point
        perform(scroll.endSeries(at: point))
        let click = buttons.press(button, clickCount: clickCount)
        session.sendInput("Click") { client in CoreInput.click(client, point, click) }
    }

    // A release that cannot be placed goes where the pointer was last, so that no button stays
    // down on the Mac.
    func release(_ button: PointerButton, at point: FramebufferPoint?) {
        guard !activationClicks.dropsRelease(button) else { return }
        lastPoint = point ?? lastPoint
        guard let click = buttons.release(button), let point = lastPoint else { return }
        session.sendInput("Click") { client in CoreInput.click(client, point, click) }
    }

    func scroll(_ fields: ScrollFields, at point: FramebufferPoint) {
        lastPoint = point
        perform(scroll.actions(for: fields, at: point))
    }

    private func perform(_ actions: [ScrollAction]) {
        for action in actions {
            switch action {
            case .seriesBegin(let point):
                session.sendInput("Gesture") { client in
                    CoreInput.series(client, begin: true, at: point)
                }
            case .step(var step):
                step.buttons = buttons.mask
                session.sendScroll(step)
            case .seriesEnd(let point):
                session.sendInput("Gesture") { client in
                    CoreInput.series(client, begin: false, at: point)
                }
            }
        }
    }

    // Each gesture ends a scroll's open series before it, as on the Mac's own trackpad.
    func magnify(by amount: Double, phase: GesturePhase, at point: FramebufferPoint) {
        perform(scroll.endSeries(at: point))
        let phase = CoreInput.gesturePhase(phase)
        session.sendInput("Gesture") { client in
            cue_client_magnify(
                client, amount, point.x, point.y, phase, UInt64(CUE_DEFAULT_GESTURE_MASK))
        }
    }

    func rotate(by degrees: Double, phase: GesturePhase, at point: FramebufferPoint) {
        perform(scroll.endSeries(at: point))
        let phase = CoreInput.gesturePhase(phase)
        session.sendInput("Gesture") { client in
            cue_client_rotate(
                client, degrees, point.x, point.y, phase, UInt64(CUE_DEFAULT_GESTURE_MASK))
        }
    }

    func smartMagnify(at point: FramebufferPoint) {
        perform(scroll.endSeries(at: point))
        session.sendInput("Gesture") { client in
            cue_client_smart_magnify(client, point.x, point.y)
        }
    }

    func quickLook(at point: FramebufferPoint) {
        perform(scroll.endSeries(at: point))
        session.sendInput("Gesture") { client in cue_client_quick_look(client, point.x, point.y) }
    }
}
