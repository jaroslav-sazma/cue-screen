import Dispatch
import Synchronization

// Control-Command-Q, the shortcut that locks a Mac's screen, as its keys. The Mac shows its lock
// screen next, which its layout marks.
nonisolated enum ScreenLock {
    static let q: UInt32 = 0x71
    static let keys: [KeyEvent] = [
        .press(Keysym.controlLeft), .press(Keysym.commandLeft), .press(q), .release(q),
        .release(Keysym.commandLeft), .release(Keysym.controlLeft),
    ]
    // How long a disconnect waits for the lock screen before it goes ahead anyway.
    static let wait: Double = 2
    // How long this Mac's sleep is held off for all the lock screens together.
    static let sleepWait: Double = 2.5
}

// Whether one connection's Mac shows its lock screen, as the core's thread reports it, for a
// thread that waits in a group without the main queue: the group is left once, when the lock
// screen shows, the connection ends, or the waiter settles.
nonisolated final class LockScreenWatch: Sendable {
    private struct State {
        var shown = false
        var ended = false
        var requested = false
        var group: DispatchGroup?
    }

    private let state = Mutex(State())

    // A group released while still entered traps in libdispatch.
    deinit {
        state.withLock { state in
            state.group?.leave()
            state.group = nil
        }
    }

    // Before the shortcut goes out: from then on a session off the console takes any layout as its
    // lock screen, since there the Mac flags none.
    func lockRequested() {
        state.withLock { $0.requested = true }
    }

    func layoutArrived(lockScreen: Bool, offConsole: Bool) {
        state.withLock { state in
            let locked = lockScreen || (state.requested && offConsole)
            state.shown = locked
            if locked {
                state.group?.leave()
                state.group = nil
            }
        }
    }

    // Whether the latest layout showed the lock screen, by the same rule as the wait.
    var isShown: Bool {
        state.withLock { $0.shown }
    }

    func connectionEnded() {
        state.withLock { state in
            state.ended = true
            state.group?.leave()
            state.group = nil
        }
    }

    // Nothing to wait for when the lock screen shows already or the connection ended.
    func join(_ group: DispatchGroup) {
        state.withLock { state in
            guard !state.shown, !state.ended, state.group == nil else { return }
            group.enter()
            state.group = group
        }
    }

    // After the wait: whether the lock screen shows.
    func settle() -> Bool {
        state.withLock { state in
            state.group?.leave()
            state.group = nil
            return state.shown
        }
    }
}
