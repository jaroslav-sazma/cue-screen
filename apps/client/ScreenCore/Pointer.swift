import CoreGraphics

// A point of the framebuffer, in its pixels, as the Mac reads a pointer's position.
nonisolated struct FramebufferPoint: Equatable, Sendable {
    let x: UInt16
    let y: UInt16
}

nonisolated enum PointerMapping {
    // Where a point of a view lands in the framebuffer: the inverse of the renderer, which draws
    // `source` into the viewport WindowGeometry gives its drawable. `location` is in the view's
    // points, AppKit's way up; a point outside the picture, as in a drag past the window or on
    // the black bars, goes to the nearest pixel of `source`.
    static func framebufferPoint(
        _ location: CGPoint, viewSize: CGSize, drawableSize: CGSize, insets: PixelInsets,
        source: CGRect
    ) -> FramebufferPoint? {
        guard viewSize.width > 0, viewSize.height > 0, drawableSize.width > 0,
            drawableSize.height > 0, source.width >= 1, source.height >= 1
        else { return nil }
        let viewport = WindowGeometry.viewport(
            source: source.size, drawable: drawableSize, insets: insets)
        guard viewport.width > 0, viewport.height > 0 else { return nil }
        let pixel = CGPoint(
            x: location.x * drawableSize.width / viewSize.width,
            y: (viewSize.height - location.y) * drawableSize.height / viewSize.height)
        let x = source.minX + (pixel.x - viewport.minX) * source.width / viewport.width
        let y = source.minY + (pixel.y - viewport.minY) * source.height / viewport.height
        return FramebufferPoint(
            x: clamp(x.rounded(.down), source.minX, source.maxX - 1),
            y: clamp(y.rounded(.down), source.minY, source.maxY - 1))
    }

    private static func clamp(_ value: CGFloat, _ low: CGFloat, _ high: CGFloat) -> UInt16 {
        let bounded = value.isFinite ? max(low, min(high, value)) : low
        return UInt16(max(0, min(65535, bounded)))
    }
}

// The Mac reads the button mask as CGMouseButton numbers: right is bit 1, middle bit 2.
nonisolated enum PointerButton: UInt8, Sendable {
    case left = 0x01
    case right = 0x02
    case middle = 0x04

    // AppKit's buttonNumber; the fourth and further buttons have no bit the Mac reads.
    init?(buttonNumber: Int) {
        switch buttonNumber {
        case 0: self = .left
        case 1: self = .right
        case 2: self = .middle
        default: return nil
        }
    }
}

// A press or release as the click message carries it: the mask after it and the press's count.
nonisolated struct PointerClick: Equatable, Sendable {
    let buttons: UInt8
    let clicks: UInt8
}

nonisolated struct PointerButtons: Equatable, Sendable {
    private(set) var mask: UInt8 = 0
    private var counts: [UInt8: UInt8] = [:]

    // `clickCount` is AppKit's, which the message carries from 1 to 7.
    mutating func press(_ button: PointerButton, clickCount: Int) -> PointerClick {
        let clicks = UInt8(max(1, min(7, clickCount)))
        mask |= button.rawValue
        counts[button.rawValue] = clicks
        return PointerClick(buttons: mask, clicks: clicks)
    }

    // A release repeats its press's count; one without a press sends nothing.
    mutating func release(_ button: PointerButton) -> PointerClick? {
        guard let clicks = counts.removeValue(forKey: button.rawValue) else { return nil }
        mask &= ~button.rawValue
        return PointerClick(buttons: mask, clicks: clicks)
    }

    mutating func releaseAll() -> [PointerClick] {
        [PointerButton.left, .right, .middle].compactMap { release($0) }
    }
}

nonisolated struct PointerMove: Equatable, Sendable {
    let point: FramebufferPoint
    let buttons: UInt8
}

// The click that brings the app forward stays with this Mac, and so does its release: the first
// press after the app became active, if it was made before, or any press while the app is not
// active. Times are seconds since startup, as NSEvent counts them.
nonisolated struct ActivationClicks: Sendable {
    private var activatedAt: Double?
    private var dropped: Set<UInt8> = []

    mutating func appWillBecomeActive(at time: Double) {
        activatedAt = time
    }

    mutating func dropsPress(_ button: PointerButton, at timestamp: Double, appActive: Bool)
        -> Bool
    {
        let activating = !appActive || activatedAt.map { timestamp <= $0 } == true
        activatedAt = nil
        if activating {
            dropped.insert(button.rawValue)
        } else {
            dropped.remove(button.rawValue)
        }
        return activating
    }

    mutating func dropsRelease(_ button: PointerButton) -> Bool {
        dropped.remove(button.rawValue) != nil
    }
}
