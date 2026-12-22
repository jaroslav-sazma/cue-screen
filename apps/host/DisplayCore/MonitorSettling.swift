// A monitor switched on or off may vanish and come back for a moment, as a TV does over HDMI while
// it wakes or goes to standby. A monitor that appears is taken at once; the virtual displays come
// back only once it has stayed away for the whole delay.
nonisolated struct MonitorSettling: Sendable {
    static let delay: Duration = .seconds(3)

    enum Timer: Equatable, Sendable {
        case arm
        case cancel
    }

    private var applied: DesiredDisplays?
    private var waiting = false
    private var expired = false

    mutating func filter(_ desired: DesiredDisplays) -> (desired: DesiredDisplays, timer: Timer?) {
        if let held = applied, case .release(.physicalMonitor) = held, case .virtual = desired,
            !expired
        {
            guard !waiting else { return (held, nil) }
            waiting = true
            return (held, .arm)
        }
        let timer: Timer? = waiting ? .cancel : nil
        applied = desired
        waiting = false
        expired = false
        return (desired, timer)
    }

    mutating func expire() {
        guard waiting else { return }
        waiting = false
        expired = true
    }
}
