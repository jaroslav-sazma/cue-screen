nonisolated struct DisplayIdentity: Equatable, Hashable, Sendable {
    let vendor: UInt32
    let product: UInt32
    let serial: UInt32
}

nonisolated enum CueDisplayIdentity {
    // The EDID manufacturer code "CUE" packed as three 5-bit letters, so that macOS keeps the
    // arrangement of the virtual displays across restarts of the agent.
    static let vendor: UInt32 = (3 << 10) | (21 << 5) | 5

    static func identity(for role: DisplayRole) -> DisplayIdentity {
        switch role {
        case .main: DisplayIdentity(vendor: vendor, product: 1, serial: 1)
        case .secondary: DisplayIdentity(vendor: vendor, product: 2, serial: 2)
        }
    }

    static func role(of identity: DisplayIdentity) -> DisplayRole? {
        [DisplayRole.main, .secondary].first { Self.identity(for: $0) == identity }
    }
}

nonisolated struct OnlineDisplay: Equatable, Sendable {
    let id: UInt32
    let identity: DisplayIdentity
}

nonisolated enum DisplayClass: Equatable, Sendable {
    case cue
    case physical
    case systemFallback
}

nonisolated enum DisplayClassifier {
    // The display macOS creates when no monitor is attached reports the vendor "unkn" and the
    // model "virt" as four-character codes, measured on macOS 27. It stands in for a missing
    // monitor and never counts as one.
    static let systemFallbackVendor: UInt32 = 0x756e_6b6e
    static let systemFallbackProduct: UInt32 = 0x7669_7274

    // The agent's own displays are recognised by the IDs it holds as well as by their identity,
    // so that one is never mistaken for a monitor if macOS reports its identity differently.
    static func classify(_ display: OnlineDisplay, ownIDs: Set<UInt32> = []) -> DisplayClass {
        if ownIDs.contains(display.id) || CueDisplayIdentity.role(of: display.identity) != nil {
            return .cue
        }
        if display.identity.vendor == systemFallbackVendor
            && display.identity.product == systemFallbackProduct
        {
            return .systemFallback
        }
        return .physical
    }
}

nonisolated enum ReleaseReason: Equatable, Sendable {
    case notAtConsole
    case physicalMonitor(UInt32)
    case unavailable
}

nonisolated enum DesiredDisplays: Equatable, Sendable, CustomStringConvertible {
    case virtual([VirtualDisplaySpec])
    case release(ReleaseReason)

    var description: String {
        switch self {
        case .virtual(let specs):
            "virtual "
                + specs.map { "\($0.widthPoints)×\($0.heightPoints)@\($0.scale)x" }
                .joined(separator: ", ")
        case .release(let reason): "release (\(reason))"
        }
    }
}

nonisolated enum CoordinatorPolicy {
    static func decide(
        atConsole: Bool,
        displays: [OnlineDisplay],
        ownIDs: Set<UInt32> = [],
        settings: DisplaySettings,
        virtualDisplaysAvailable: Bool
    ) -> DesiredDisplays {
        guard atConsole else { return .release(.notAtConsole) }
        guard virtualDisplaysAvailable else { return .release(.unavailable) }
        if let monitor = displays.first(where: {
            DisplayClassifier.classify($0, ownIDs: ownIDs) == .physical
        }) {
            return .release(.physicalMonitor(monitor.id))
        }
        let usable = settings.isValid ? settings : .default
        return .virtual(usable.activeDisplays)
    }
}

nonisolated struct DisplayOrigin: Equatable, Sendable {
    let x: Int
    let y: Int
}

nonisolated enum VirtualLayout {
    // The main display sits at the origin, which is what makes it the main display; a secondary
    // one sits to its right, top-aligned.
    static func origins(for specs: [VirtualDisplaySpec]) -> [DisplayOrigin] {
        var x = 0
        return specs.map { spec in
            defer { x += spec.widthPoints }
            return DisplayOrigin(x: x, y: 0)
        }
    }

    static func totalWidth(of specs: [VirtualDisplaySpec]) -> Int {
        specs.reduce(0) { $0 + $1.widthPoints }
    }
}
