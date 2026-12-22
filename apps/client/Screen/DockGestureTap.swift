import ApplicationServices
import Foundation
import Synchronization

// An active event tap for every gesture and DockControl event, on a thread of its own. It
// passes them unchanged but for the Dock's horizontal and vertical swipes it sees begin, which it
// keeps from the Dock and reports once their direction is clear. Creating it needs the
// Accessibility permission.
nonisolated final class DockGestureTap: @unchecked Sendable {
    private let tracker = Mutex(DockSwipeTracker())
    private let stopped = Atomic(false)
    private let onSwipe: @Sendable (DockSwipeDirection) -> Void
    // Set before the thread starts, and the run loop before `ready` is signalled; both are read
    // only after.
    private var port: CFMachPort?
    private var runLoop: CFRunLoop?

    private init(onSwipe: @escaping @Sendable (DockSwipeDirection) -> Void) {
        self.onSwipe = onSwipe
    }

    // Nil when the tap could not be created, for want of the permission.
    static func start(onSwipe: @escaping @Sendable (DockSwipeDirection) -> Void)
        -> DockGestureTap?
    {
        let tap = DockGestureTap(onSwipe: onSwipe)
        let context = Unmanaged.passRetained(tap)
        let mask =
            CGEventMask(1) << DockSwipeField.gestureEvent
            | CGEventMask(1) << DockSwipeField.dockControlEvent
        guard
            let port = CGEvent.tapCreate(
                tap: .cgSessionEventTap, place: .headInsertEventTap, options: .defaultTap,
                eventsOfInterest: mask, callback: dockGestureTapCallback,
                userInfo: context.toOpaque())
        else {
            context.release()
            return nil
        }
        tap.port = port
        let ready = DispatchSemaphore(value: 0)
        let thread = Thread {
            tap.run(ready: ready)
            context.release()
        }
        thread.name = "app.cue.screen.gesture-tap"
        thread.qualityOfService = .userInteractive
        thread.start()
        ready.wait()
        return tap.runLoop == nil ? nil : tap
    }

    private func run(ready: DispatchSemaphore) {
        let runLoop = CFRunLoopGetCurrent()
        let source = port.flatMap { CFMachPortCreateRunLoopSource(nil, $0, 0) }
        if let source {
            CFRunLoopAddSource(runLoop, source, .commonModes)
            self.runLoop = runLoop
        }
        ready.signal()
        if let source {
            while !stopped.load(ordering: .acquiring) {
                CFRunLoopRunInMode(.defaultMode, 3600, false)
            }
            CFRunLoopRemoveSource(runLoop, source, .commonModes)
        }
        if let port {
            CFMachPortInvalidate(port)
        }
    }

    // A stop between the loop's check and its next run would be lost; a block waits for the run.
    func stop() {
        guard !stopped.exchange(true, ordering: .acquiringAndReleasing) else { return }
        if let port {
            CGEvent.tapEnable(tap: port, enable: false)
        }
        if let runLoop {
            CFRunLoopPerformBlock(runLoop, CFRunLoopMode.commonModes.rawValue) {
                CFRunLoopStop(CFRunLoopGetCurrent())
            }
            CFRunLoopWakeUp(runLoop)
        }
    }

    fileprivate func handle(_ type: CGEventType, _ event: CGEvent) -> Unmanaged<CGEvent>? {
        let pass = Unmanaged.passUnretained(event)
        if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
            tracker.withLock { $0.reset() }
            if !stopped.load(ordering: .acquiring), AXIsProcessTrusted(), let port {
                CGEvent.tapEnable(tap: port, enable: true)
            }
            return pass
        }
        let swipe = DockSwipeEvent(
            eventType: Self.integer(event, DockSwipeField.eventType),
            hidType: Self.integer(event, DockSwipeField.hidType),
            phase: Self.integer(event, DockSwipeField.phase),
            motion: Self.integer(event, DockSwipeField.motion),
            progress: Self.double(event, DockSwipeField.progress),
            velocityX: Self.double(event, DockSwipeField.velocityX),
            velocityY: Self.double(event, DockSwipeField.velocityY))
        let (verdict, direction) = tracker.withLock { $0.handle(swipe) }
        if let direction {
            onSwipe(direction)
        }
        switch verdict {
        case .pass:
            return pass
        case .swallow:
            return nil
        case .passZeroed:
            for field in [
                DockSwipeField.progress, DockSwipeField.velocityX, DockSwipeField.velocityY,
            ] {
                event.setDoubleValueField(Self.field(field), value: 0)
            }
            return pass
        }
    }

    // The fields are private, so not among CGEventField's cases.
    private static func field(_ number: UInt32) -> CGEventField {
        unsafeBitCast(number, to: CGEventField.self)
    }

    private static func integer(_ event: CGEvent, _ number: UInt32) -> Int64 {
        event.getIntegerValueField(field(number))
    }

    private static func double(_ event: CGEvent, _ number: UInt32) -> Double {
        event.getDoubleValueField(field(number))
    }
}

nonisolated private func dockGestureTapCallback(
    proxy: CGEventTapProxy, type: CGEventType, event: CGEvent, context: UnsafeMutableRawPointer?
) -> Unmanaged<CGEvent>? {
    guard let context else { return Unmanaged.passUnretained(event) }
    return Unmanaged<DockGestureTap>.fromOpaque(context).takeUnretainedValue().handle(type, event)
}
