import CoreGraphics

final class DisplayObserver {
    private let onChange: (CGDirectDisplayID) -> Void
    private var registered = false

    init(onChange: @escaping (CGDirectDisplayID) -> Void) {
        self.onChange = onChange
    }

    // The callback arrives on the main thread, from the application's event processing or from
    // inside the process's own display configuration call. Unregistering needs the very same
    // function and pointer.
    private static let callback: CGDisplayReconfigurationCallBack = { display, flags, info in
        guard let info, !flags.contains(.beginConfigurationFlag) else { return }
        let observer = Unmanaged<DisplayObserver>.fromOpaque(info).takeUnretainedValue()
        MainActor.assumeIsolated { observer.onChange(display) }
    }

    isolated deinit {
        stop()
    }

    func start() {
        guard !registered else { return }
        registered = true
        CGDisplayRegisterReconfigurationCallback(
            Self.callback, Unmanaged.passUnretained(self).toOpaque())
    }

    func stop() {
        guard registered else { return }
        registered = false
        CGDisplayRemoveReconfigurationCallback(
            Self.callback, Unmanaged.passUnretained(self).toOpaque())
    }
}
