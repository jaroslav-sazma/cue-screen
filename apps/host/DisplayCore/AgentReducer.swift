nonisolated struct AgentObservation: Equatable, Sendable {
    let desired: DesiredDisplays
    let allActive: Bool
    let mainIsVirtual: Bool
}

nonisolated enum AgentEvent: Equatable, Sendable {
    case observed(AgentObservation)
    case created(Bool)
    case deadlineExpired
    // A wake, a session becoming or resigning active, a change of the console user or of the
    // settings: a new situation in which displays that failed before may come up.
    case retryAllowed
    case terminatedBySystem
    case displaysChanged
}

nonisolated enum AgentAction: Equatable, Sendable {
    case create([VirtualDisplaySpec])
    case configureAsMain
    case makeMain(UInt32)
    case release
    case armDeadline
    case cancelDeadline
}

nonisolated struct AgentState: Equatable, Sendable {
    static let maximumMainAttempts = 3
    static let maximumTerminations = 2
    static let maximumCreationFailures = 5

    var specs: [VirtualDisplaySpec] = []
    var everActive = false
    var waitingForActivation = false
    var mainAttempts = 0
    var terminations = 0
    var failedSpecs: [VirtualDisplaySpec]?
    var creationFailures = 0
    var creationFailed = false
}

// Every retry needs an event from outside — a new situation, or for a failed creation a change of
// the displays, of which a bounded number per situation counts — so that nothing here can loop on
// its own: displays that never come online or keep being ended by macOS are given up until then.
nonisolated enum AgentReducer {
    static func step(_ state: inout AgentState, _ event: AgentEvent) -> [AgentAction] {
        switch event {
        case .observed(let observation):
            return observe(&state, observation)
        case .created(let succeeded):
            if !succeeded {
                state.failedSpecs = state.specs
                state.specs = []
                state.creationFailures += 1
                state.creationFailed = true
            }
            return []
        // A virtual display released while the displays sleep keeps its identity until they wake,
        // and macOS refuses a new display with that identity until then; it announces the removal
        // by a change of the displays, so a failed creation is tried again then, a bounded number
        // of times per situation, successes included.
        case .displaysChanged:
            guard state.creationFailed, state.creationFailures < AgentState.maximumCreationFailures
            else { return [] }
            state.creationFailed = false
            state.failedSpecs = nil
            return []
        case .deadlineExpired:
            guard state.waitingForActivation else { return [] }
            state.waitingForActivation = false
            state.failedSpecs = state.specs
            state.specs = []
            return [.release]
        case .retryAllowed:
            state.failedSpecs = nil
            state.mainAttempts = 0
            state.terminations = 0
            state.creationFailures = 0
            state.creationFailed = false
            // Displays created in a situation that has just changed, such as a session that was
            // not yet at the console, may never come online; they are made again in the new one.
            guard !state.specs.isEmpty, !state.everActive else { return [] }
            state = AgentState()
            return [.cancelDeadline, .release]
        case .terminatedBySystem:
            guard !state.specs.isEmpty else { return [] }
            let terminations = state.terminations + 1
            let givenUp = !state.everActive || terminations >= AgentState.maximumTerminations
            state = AgentState(
                terminations: terminations, failedSpecs: givenUp ? state.specs : state.failedSpecs,
                creationFailures: state.creationFailures)
            return [.cancelDeadline, .release]
        }
    }

    private static func observe(_ state: inout AgentState, _ observation: AgentObservation)
        -> [AgentAction]
    {
        switch observation.desired {
        case .release(let reason):
            state.failedSpecs = nil
            guard !state.specs.isEmpty else { return [] }
            state = AgentState()
            if case .physicalMonitor(let monitor) = reason {
                return [.cancelDeadline, .makeMain(monitor), .release]
            }
            return [.cancelDeadline, .release]

        case .virtual(let specs):
            guard state.failedSpecs != specs else { return [] }
            guard state.specs == specs else {
                state = AgentState(
                    specs: specs, terminations: state.terminations, failedSpecs: state.failedSpecs,
                    creationFailures: state.creationFailures)
                return [.cancelDeadline, .create(specs)]
            }
            guard observation.allActive else {
                guard !state.everActive, !state.waitingForActivation else { return [] }
                state.waitingForActivation = true
                return [.armDeadline]
            }
            var actions: [AgentAction] = []
            if state.waitingForActivation {
                state.waitingForActivation = false
                actions.append(.cancelDeadline)
            }
            state.everActive = true
            if observation.mainIsVirtual {
                state.mainAttempts = 0
            } else if state.mainAttempts < AgentState.maximumMainAttempts {
                state.mainAttempts += 1
                actions.append(.configureAsMain)
            }
            return actions
        }
    }
}
