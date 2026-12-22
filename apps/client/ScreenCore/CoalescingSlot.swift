import Synchronization

// One message waiting on the input queue that later ones of its kind join until the queue takes
// it: the latest pointer position, or the sum of a gesture's scrolls. Once taken it is closed,
// and the next one needs a slot and a turn of the queue of its own.
nonisolated final class CoalescingSlot<Value: Sendable>: Sendable {
    private let state: Mutex<(value: Value?, open: Bool)>

    init(_ value: Value) {
        state = Mutex((value, true))
    }

    // False when the slot was taken or `merge` declines; nothing changed then.
    func offer(_ value: Value, merge: (Value, Value) -> Value?) -> Bool {
        state.withLock { state in
            guard state.open, let current = state.value, let merged = merge(current, value)
            else { return false }
            state.value = merged
            return true
        }
    }

    func take() -> Value? {
        state.withLock { state in
            state.open = false
            defer { state.value = nil }
            return state.value
        }
    }
}
