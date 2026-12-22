import AppKit
import Carbon.HIToolbox
import QuartzCore

// One remote display: a Metal layer that a display link redraws at the screen's own rate, but
// only while there is something new to show; in between the link sleeps. Not a
// CAMetalDisplayLink: its drawable was measured to be shown three refreshes after its callback,
// whatever its preferredFrameLatency.
final class RemoteDisplayView: NSView {
    private let metalLayer = CAMetalLayer()
    private let picture: FramePicture
    private let session: CoreSession
    let input: SessionInput
    private let renderer: Renderer
    private var link: CADisplayLink?
    private var needsRender = true
    private var tracking: NSTrackingArea?

    var source: CGRect {
        didSet { if source != oldValue { setNeedsRender() } }
    }

    var cursor: NSCursor = .arrow {
        didSet { window?.invalidateCursorRects(for: self) }
    }

    init(
        picture: FramePicture, session: CoreSession, input: SessionInput, renderer: Renderer,
        source: CGRect
    ) {
        self.picture = picture
        self.session = session
        self.input = input
        self.renderer = renderer
        self.source = source
        super.init(frame: .zero)
        metalLayer.device = renderer.device
        metalLayer.pixelFormat = .bgra8Unorm
        metalLayer.framebufferOnly = true
        metalLayer.isOpaque = true
        metalLayer.maximumDrawableCount = 2
        metalLayer.colorspace = CGColorSpace(name: CGColorSpace.sRGB)
        metalLayer.backgroundColor = NSColor.black.cgColor
        wantsLayer = true
        layerContentsRedrawPolicy = .never
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("not used")
    }

    override func makeBackingLayer() -> CALayer {
        metalLayer
    }

    override var isOpaque: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        link?.invalidate()
        link = nil
        guard window != nil else { return }
        let link = displayLink(target: self, selector: #selector(refresh))
        link.preferredFrameRateRange = CAFrameRateRange(minimum: 30, maximum: 120, preferred: 120)
        link.add(to: .main, forMode: .common)
        self.link = link
        updateDrawableSize()
        setNeedsRender()
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        updateDrawableSize()
    }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        updateDrawableSize()
    }

    func setNeedsRender() {
        needsRender = true
        link?.isPaused = false
    }

    func stop() {
        link?.invalidate()
        link = nil
    }

    private func updateDrawableSize() {
        let scale = window?.backingScaleFactor ?? 2
        metalLayer.contentsScale = scale
        let size = CGSize(
            width: (bounds.width * scale).rounded(), height: (bounds.height * scale).rounded())
        if size.width > 0, size.height > 0, size != metalLayer.drawableSize {
            metalLayer.drawableSize = size
            setNeedsRender()
        }
    }

    @objc private func refresh(_ link: CADisplayLink) {
        guard needsRender else {
            link.isPaused = true
            return
        }
        // nextDrawable() blocks the main thread while both drawables are held, for up to a second.
        // Without a drawable the picture stays wanted, and the next refresh asks again.
        guard let drawable = metalLayer.nextDrawable() else { return }
        needsRender = false
        let interval = picture.update(from: session, device: renderer.device)
        renderer.draw(
            picture, source: source, insets: insets, into: drawable,
            reader: ObjectIdentifier(self), interval: interval)
    }

    // The picture stays below the camera housing; black fills what of its row the view covers.
    private var insets: PixelInsets {
        guard let window, let screen = window.screen else { return .zero }
        let safe = screen.safeAreaInsets
        let safeArea = CGRect(
            x: screen.frame.minX + safe.left, y: screen.frame.minY + safe.bottom,
            width: screen.frame.width - safe.left - safe.right,
            height: screen.frame.height - safe.top - safe.bottom)
        return WindowGeometry.insets(
            of: window.convertToScreen(convert(bounds, to: nil)), on: screen.frame,
            outside: safeArea, scale: window.backingScaleFactor)
    }

    // While the view is first responder, the keys of the app's menus go to the Mac too; the
    // menus stay reachable with the pointer. F1 is the client's own: it toggles full screen and
    // never reaches the Mac.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard event.type == .keyDown, hasKeys else {
            return super.performKeyEquivalent(with: event)
        }
        keyDown(with: event)
        return true
    }

    override func keyDown(with event: NSEvent) {
        guard event.keyCode != KeyMap.reserved else {
            if !event.isARepeat {
                window?.toggleFullScreen(nil)
            }
            return
        }
        input.keyDown(event)
    }

    override func keyUp(with event: NSEvent) {
        guard event.keyCode != KeyMap.reserved else { return }
        input.keyUp(event)
    }

    override func flagsChanged(with event: NSEvent) {
        input.flagsChanged(event)
    }

    private var hasKeys: Bool {
        window?.isKeyWindow == true && window?.firstResponder === self
    }

    // AppKit does not deliver the release of a key pressed with Command, so every release meant
    // for a session view is taken before AppKit sees it.
    static func forwardKeyUps() {
        _ = NSEvent.addLocalMonitorForEvents(matching: .keyUp) { event in
            guard let view = event.window?.firstResponder as? RemoteDisplayView,
                event.window?.isKeyWindow == true
            else { return event }
            view.keyUp(with: event)
            return nil
        }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let tracking {
            removeTrackingArea(tracking)
        }
        let area = NSTrackingArea(
            rect: .zero, options: [.mouseMoved, .activeInActiveApp, .inVisibleRect], owner: self)
        addTrackingArea(area)
        tracking = area
    }

    // A click that moves between the windows of the active app goes to the Mac, as onto two
    // displays of one Mac; the one that brings the app forward SessionInput keeps back.
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool {
        true
    }

    override func mouseMoved(with event: NSEvent) { move(event) }
    override func mouseDragged(with event: NSEvent) { move(event) }
    override func rightMouseDragged(with event: NSEvent) { move(event) }
    override func otherMouseDragged(with event: NSEvent) { move(event) }
    override func mouseDown(with event: NSEvent) { press(.left, event) }
    override func mouseUp(with event: NSEvent) { release(.left, event) }
    override func rightMouseDown(with event: NSEvent) { press(.right, event) }
    override func rightMouseUp(with event: NSEvent) { release(.right, event) }

    override func otherMouseDown(with event: NSEvent) {
        if let button = PointerButton(buttonNumber: event.buttonNumber) {
            press(button, event)
        }
    }

    override func otherMouseUp(with event: NSEvent) {
        if let button = PointerButton(buttonNumber: event.buttonNumber) {
            release(button, event)
        }
    }

    private func move(_ event: NSEvent) {
        if let point = framebufferPoint(event) {
            input.move(to: point)
        }
    }

    private func press(_ button: PointerButton, _ event: NSEvent) {
        if let point = framebufferPoint(event) {
            input.press(button, at: point, clickCount: event.clickCount, event: event)
        }
    }

    private func release(_ button: PointerButton, _ event: NSEvent) {
        input.release(button, at: framebufferPoint(event))
    }

    override func scrollWheel(with event: NSEvent) {
        guard let point = framebufferPoint(event), let cgEvent = event.cgEvent else { return }
        func integer(_ field: CGEventField) -> Int64 { cgEvent.getIntegerValueField(field) }
        func double(_ field: CGEventField) -> Double { cgEvent.getDoubleValueField(field) }
        let fields = ScrollFields(
            lines: (
                integer(.scrollWheelEventDeltaAxis1), integer(.scrollWheelEventDeltaAxis2),
                integer(.scrollWheelEventDeltaAxis3)
            ),
            fixedLines: (
                double(.scrollWheelEventFixedPtDeltaAxis1),
                double(.scrollWheelEventFixedPtDeltaAxis2),
                double(.scrollWheelEventFixedPtDeltaAxis3)
            ),
            points: (
                integer(.scrollWheelEventPointDeltaAxis1),
                integer(.scrollWheelEventPointDeltaAxis2),
                integer(.scrollWheelEventPointDeltaAxis3)
            ),
            phase: UInt32(clamping: integer(.scrollWheelEventScrollPhase)),
            momentum: UInt32(clamping: integer(.scrollWheelEventMomentumPhase)),
            count: UInt32(clamping: integer(.scrollWheelEventScrollCount)),
            continuous: integer(.scrollWheelEventIsContinuous) != 0,
            instantMouser: integer(.scrollWheelEventInstantMouser) != 0,
            invertedFromDevice: event.isDirectionInvertedFromDevice)
        input.scroll(fields, at: point)
    }

    override func magnify(with event: NSEvent) {
        guard let point = framebufferPoint(event) else { return }
        input.magnify(
            by: Double(event.magnification), phase: GesturePhase(eventPhase: event.phase.rawValue),
            at: point)
    }

    override func rotate(with event: NSEvent) {
        guard let point = framebufferPoint(event) else { return }
        input.rotate(
            by: Double(event.rotation), phase: GesturePhase(eventPhase: event.phase.rawValue),
            at: point)
    }

    override func smartMagnify(with event: NSEvent) {
        if let point = framebufferPoint(event) {
            input.smartMagnify(at: point)
        }
    }

    override func quickLook(with event: NSEvent) {
        if let point = framebufferPoint(event) {
            input.quickLook(at: point)
        }
    }

    private func framebufferPoint(_ event: NSEvent) -> FramebufferPoint? {
        PointerMapping.framebufferPoint(
            convert(event.locationInWindow, from: nil), viewSize: bounds.size,
            drawableSize: metalLayer.drawableSize, insets: insets, source: source)
    }

    override func resetCursorRects() {
        addCursorRect(bounds, cursor: cursor)
    }
}
