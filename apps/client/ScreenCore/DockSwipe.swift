// The trackpad's Mission Control and space-switching swipes reach no application: the window
// server hands them to the Dock as DockSwipe events, a DockControl event (CGS type 30) of HID
// event type 23, each with a Gesture event (CGS type 29) beside it. The fields are private
// CGEvent fields, as InstantSpaceSwitcher reads them.
nonisolated enum DockSwipeField {
    static let eventType: UInt32 = 55
    static let hidType: UInt32 = 110
    static let motion: UInt32 = 123
    static let progress: UInt32 = 124
    static let velocityX: UInt32 = 129
    static let velocityY: UInt32 = 130
    static let phase: UInt32 = 132

    static let gestureEvent: Int64 = 29
    static let dockControlEvent: Int64 = 30
    static let dockSwipe: Int64 = 23
    static let horizontal: Int64 = 1
    static let vertical: Int64 = 2
}

nonisolated struct DockSwipeEvent: Equatable, Sendable {
    var eventType: Int64
    var hidType: Int64 = 0
    var phase: Int64 = 0
    var motion: Int64 = 0
    var progress: Double = 0
    var velocityX: Double = 0
    var velocityY: Double = 0
}

// A swipe's direction as its event's sign gives it, and what the Mac is sent for it: Mission
// Control (⌃↑) for the fingers going up, and the spaces switched the way the Dock here does.
nonisolated enum DockSwipeDirection: Equatable, Sendable {
    case up
    case down
    case left
    case right

    // Progress and velocity are negative for `left` and `up`; which way the fingers went for
    // that depends on the natural scrolling setting, see `keysym(naturalScrolling:)`.
    static func of(motion: Int64, value: Double) -> DockSwipeDirection? {
        guard value != 0, value.isFinite else { return nil }
        switch motion {
        case DockSwipeField.horizontal: return value < 0 ? .left : .right
        case DockSwipeField.vertical: return value < 0 ? .up : .down
        default: return nil
        }
    }

    // Measured on macOS 27: with natural scrolling off (`com.apple.swipescrolldirection` false;
    // unset is on) the event's progress turns on both axes. The Dock turns its spaces with it but
    // keeps Mission Control on the swipe up, so only a vertical swipe is read back.
    func keysym(naturalScrolling: Bool) -> UInt32? {
        switch self {
        case .up: naturalScrolling ? Keysym.up : nil
        case .down: naturalScrolling ? nil : Keysym.up
        case .left: Keysym.left
        case .right: Keysym.right
        }
    }
}

nonisolated enum DockSwipeVerdict: Equatable, Sendable {
    case pass
    case swallow
    // Ended goes to the Dock with no progress and no velocity, so that it does not keep a
    // swipe it never saw begin.
    case passZeroed
}

// What the event tap does with each event: a horizontal or vertical swipe it saw begin is the
// Mac's; every other gesture of the Dock — a pinch, a swipe from an edge — stays the Dock's. A
// swipe whose beginning names no motion goes to the Dock until an event names one. Its direction
// is decided when the fingers lift, as the Dock decides it: the way the swipe went, unless the
// fingers were moving back by then, and one that is cancelled or swung back goes nowhere.
nonisolated struct DockSwipeTracker: Sendable {
    private enum State: Equatable, Sendable {
        case idle
        case undecided
        case taken(motion: Int64)
    }

    private var state = State.idle
    private var progress: Double = 0
    // A swipe that was the Mac's when the tap was turned off: its Dock never saw it begin.
    private var orphaned = false

    var tracking: Bool {
        if case .taken = state { true } else { false }
    }

    mutating func handle(_ event: DockSwipeEvent) -> (DockSwipeVerdict, DockSwipeDirection?) {
        if event.eventType == DockSwipeField.gestureEvent {
            return (tracking ? .swallow : .pass, nil)
        }
        guard event.eventType == DockSwipeField.dockControlEvent,
            event.hidType == DockSwipeField.dockSwipe
        else { return (.pass, nil) }
        let phase = GesturePhase(rawValue: UInt32(clamping: event.phase))
        let ends = phase == .ended || phase == .cancelled
        if phase == .began {
            state = .undecided
            progress = 0
            orphaned = false
        }
        if state == .undecided {
            switch event.motion {
            case DockSwipeField.horizontal, DockSwipeField.vertical:
                state = .taken(motion: event.motion)
            case 0:
                if ends { state = .idle }
                return (.pass, nil)
            default:
                state = .idle
                return (.pass, nil)
            }
        }
        guard case .taken(let motion) = state else {
            guard orphaned, ends else { return (.pass, nil) }
            orphaned = false
            return (phase == .ended ? .passZeroed : .pass, nil)
        }
        if event.progress != 0, event.progress.isFinite {
            progress = event.progress
        }
        if phase == .ended {
            state = .idle
            let velocity = motion == DockSwipeField.vertical ? event.velocityY : event.velocityX
            let direction = Self.direction(motion: motion, progress: progress, velocity: velocity)
            return (.passZeroed, direction)
        }
        // A cancelled swipe still ends at the Dock, with no distance, as an ended one does: the
        // Dock may have seen its beginning.
        if phase == .cancelled {
            state = .idle
            return (.passZeroed, nil)
        }
        return (.swallow, nil)
    }

    // The tap was turned off: what it missed went to the Dock, so a swipe that was the Mac's
    // ends at the Dock with no distance.
    mutating func reset() {
        orphaned = tracking
        state = .idle
    }

    static func direction(motion: Int64, progress: Double, velocity: Double)
        -> DockSwipeDirection?
    {
        let moved = DockSwipeDirection.of(motion: motion, value: progress)
        let moving = DockSwipeDirection.of(motion: motion, value: velocity)
        guard let moved, let moving else { return moved ?? moving }
        return moved == moving ? moved : nil
    }
}
