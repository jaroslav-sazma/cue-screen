// macOS's own gesture phases, which the Mac posts as they come: CGScrollPhase's values.
nonisolated enum GesturePhase: UInt32, Sendable {
    case none = 0
    case began = 1
    case changed = 2
    case ended = 4
    case cancelled = 8
    case mayBegin = 128

    // NSEvent.Phase counts differently; a stationary touch is a change of nothing.
    init(eventPhase raw: UInt) {
        switch raw {
        case 0x01: self = .began
        case 0x02, 0x04: self = .changed
        case 0x08: self = .ended
        case 0x10: self = .cancelled
        case 0x20: self = .mayBegin
        default: self = .none
        }
    }
}

nonisolated enum MomentumPhase: UInt32, Sendable {
    case none = 0
    case began = 1
    case changed = 2
    case ended = 3
}

// A scroll-wheel CGEvent's fields as AppKit hands them over: axis 1 vertical, axis 2
// horizontal, up and left positive.
nonisolated struct ScrollFields: Equatable, Sendable {
    var lines: (vertical: Int64, horizontal: Int64, third: Int64) = (0, 0, 0)
    // In lines, which the event keeps in 16.16 fixed point.
    var fixedLines: (vertical: Double, horizontal: Double, third: Double) = (0, 0, 0)
    var points: (vertical: Int64, horizontal: Int64, third: Int64) = (0, 0, 0)
    var phase: UInt32 = 0
    var momentum: UInt32 = 0
    var count: UInt32 = 0
    var continuous = false
    var instantMouser = false
    var invertedFromDevice = false

    static func == (a: ScrollFields, b: ScrollFields) -> Bool {
        a.lines == b.lines && a.fixedLines == b.fixedLines && a.points == b.points
            && a.phase == b.phase && a.momentum == b.momentum && a.count == b.count
            && a.continuous == b.continuous && a.instantMouser == b.instantMouser
            && a.invertedFromDevice == b.invertedFromDevice
    }
}

// The scroll message's fields, each triple horizontal, vertical, third axis. The deltas go as
// macOS reports them, in the direction this Mac's natural scrolling gives them, with the flag
// that says so; they are never inverted again.
nonisolated struct ScrollEvent: Equatable, Sendable {
    var lines: [Int16] = [0, 0, 0]
    var fixedLines: [Int32] = [0, 0, 0]
    var points: [Int32] = [0, 0, 0]
    var phase = GesturePhase.none
    var momentum = MomentumPhase.none
    var count: UInt32 = 0
    var flags: UInt32 = 0
    // Where the pointer is, in framebuffer pixels.
    var point = FramebufferPoint(x: 0, y: 0)

    static let instantMouser: UInt32 = 0x01
    static let continuous: UInt32 = 0x02
    static let invertedFromDevice: UInt32 = 0x04

    init() {}

    init(_ fields: ScrollFields, at point: FramebufferPoint) {
        self.point = point
        lines = [fields.lines.horizontal, fields.lines.vertical, fields.lines.third].map {
            Int16(clamping: $0)
        }
        fixedLines = [
            fields.fixedLines.horizontal, fields.fixedLines.vertical, fields.fixedLines.third,
        ].map(Self.fixed)
        points = [fields.points.horizontal, fields.points.vertical, fields.points.third].map {
            Int32(clamping: $0)
        }
        phase = GesturePhase(rawValue: fields.phase) ?? .none
        momentum = MomentumPhase(rawValue: fields.momentum) ?? .none
        count = fields.count
        flags =
            (fields.instantMouser ? Self.instantMouser : 0)
            | (fields.continuous ? Self.continuous : 0)
            | (fields.invertedFromDevice ? Self.invertedFromDevice : 0)
    }

    private static func fixed(_ lines: Double) -> Int32 {
        guard lines.isFinite else { return 0 }
        return Int32(clamping: Int64(max(-1e12, min(1e12, (lines * 65536).rounded()))))
    }

    var isWheel: Bool { phase == .none && momentum == .none }

    // While the input queue lags, scrolls of one stretch of a gesture are sent as their sum;
    // the first and last of each stretch, which carry its phases, go as they are.
    func merged(with next: ScrollEvent) -> ScrollEvent? {
        let sameStretch =
            phase == next.phase && momentum == next.momentum && flags == next.flags
            && ((phase == .changed && momentum == .none)
                || (phase == .none && momentum == .changed) || isWheel)
        guard sameStretch else { return nil }
        var sum = next
        sum.lines = zip(lines, next.lines).map { $0.addingClamped($1) }
        sum.fixedLines = zip(fixedLines, next.fixedLines).map { $0.addingClamped($1) }
        sum.points = zip(points, next.points).map { $0.addingClamped($1) }
        return sum
    }
}

extension FixedWidthInteger {
    nonisolated fileprivate func addingClamped(_ other: Self) -> Self {
        let (sum, overflow) = addingReportingOverflow(other)
        guard overflow else { return sum }
        return other < 0 ? .min : .max
    }
}

// One scroll for the Mac; inside a trackpad's gesture a gesture scroll of the same distance goes
// before it, which AppKit's swipe tracking ("swipe between pages") follows. `buttons` are those
// held meanwhile.
nonisolated struct ScrollStep: Equatable, Sendable {
    var event: ScrollEvent
    var gesture: Bool
    var buttons: UInt8 = 0

    func merged(with next: ScrollStep) -> ScrollStep? {
        guard gesture == next.gesture, buttons == next.buttons,
            let event = event.merged(with: next.event)
        else { return nil }
        return ScrollStep(event: event, gesture: gesture, buttons: buttons)
    }
}

// Without Apple's scroll message a scroll goes as the wheel bits of pointer events: a press and
// release of 0x08 up or 0x10 down for each line, at most ten, which a Mac scrolls by a little
// only, and only vertically. None go while a button is held, which their masks would release.
nonisolated enum WheelBits {
    static func masks(lines: Int16, buttons: UInt8) -> [UInt8] {
        guard buttons == 0, lines != 0 else { return [] }
        let bit: UInt8 = lines > 0 ? 0x08 : 0x10
        return Array(repeating: [bit, 0], count: min(abs(Int(lines)), 10)).flatMap { $0 }
    }
}

nonisolated enum ScrollAction: Equatable, Sendable {
    case seriesBegin(FramebufferPoint)
    case step(ScrollStep)
    case seriesEnd(FramebufferPoint)
}

// Turns the local scroll events into the Mac's: holds each gesture to the axis it starts on,
// with its momentum after it, and wraps a trackpad's gesture into a gesture series.
nonisolated struct ScrollInput: Sendable {
    enum Axis: Sendable {
        case horizontal
        case vertical
    }

    private(set) var axis: Axis?
    private(set) var inSeries = false

    mutating func actions(for fields: ScrollFields, at point: FramebufferPoint) -> [ScrollAction] {
        var event = ScrollEvent(fields, at: point)
        var actions: [ScrollAction] = []
        let trackpadGesture = fields.continuous && event.phase != .none
        if !trackpadGesture, inSeries {
            inSeries = false
            actions.append(.seriesEnd(point))
        }
        if event.phase == .began || event.phase == .mayBegin || event.isWheel {
            axis = nil
        }
        if !event.isWheel {
            event = locked(event)
        }
        if trackpadGesture, event.phase == .began, !inSeries {
            inSeries = true
            actions.append(.seriesBegin(point))
        }
        actions.append(.step(ScrollStep(event: event, gesture: inSeries)))
        if inSeries, event.phase == .ended || event.phase == .cancelled {
            inSeries = false
            actions.append(.seriesEnd(point))
        }
        if event.momentum == .ended {
            axis = nil
        }
        return actions
    }

    // A click, another gesture or the window going ends a series still open.
    mutating func endSeries(at point: FramebufferPoint) -> [ScrollAction] {
        guard inSeries else { return [] }
        inSeries = false
        return [.seriesEnd(point)]
    }

    // A scroll view keeps to an axis event by event, so a swipe that is not quite straight
    // would step sideways; the gesture keeps to the axis of its first move, the vertical one on
    // a tie, and sends nothing on the other.
    private mutating func locked(_ event: ScrollEvent) -> ScrollEvent {
        if axis == nil {
            let points = (abs(Int64(event.points[0])), abs(Int64(event.points[1])))
            let fixed = (abs(Int64(event.fixedLines[0])), abs(Int64(event.fixedLines[1])))
            let (horizontal, vertical) = points.0 + points.1 > 0 ? points : fixed
            guard horizontal > 0 || vertical > 0 else { return event }
            axis = horizontal > vertical ? .horizontal : .vertical
        }
        var event = event
        let other = axis == .horizontal ? 1 : 0
        event.lines[other] = 0
        event.fixedLines[other] = 0
        event.points[other] = 0
        return event
    }
}
