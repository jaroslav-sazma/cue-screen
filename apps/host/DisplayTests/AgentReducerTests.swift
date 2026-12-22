import Testing

struct AgentReducerTests {
    private let specs = [DisplaySettings.defaultMain]

    private func observe(
        _ desired: DesiredDisplays, active: Bool = false, mainIsVirtual: Bool = false
    ) -> AgentEvent {
        .observed(
            AgentObservation(desired: desired, allActive: active, mainIsVirtual: mainIsVirtual))
    }

    private func created(_ state: inout AgentState) {
        _ = AgentReducer.step(&state, observe(.virtual(specs)))
        _ = AgentReducer.step(&state, .created(true))
    }

    @Test func createsWaitsThenMakesMain() {
        var state = AgentState()
        #expect(
            AgentReducer.step(&state, observe(.virtual(specs))) == [
                .cancelDeadline, .create(specs),
            ])
        #expect(AgentReducer.step(&state, .created(true)).isEmpty)
        #expect(AgentReducer.step(&state, observe(.virtual(specs))) == [.armDeadline])
        #expect(AgentReducer.step(&state, observe(.virtual(specs))).isEmpty)
        #expect(
            AgentReducer.step(&state, observe(.virtual(specs), active: true)) == [
                .cancelDeadline, .configureAsMain,
            ])
        #expect(
            AgentReducer.step(&state, observe(.virtual(specs), active: true, mainIsVirtual: true))
                .isEmpty)
    }

    @Test func stopsTryingToMakeMainAfterABoundedNumberOfAttempts() {
        var state = AgentState()
        created(&state)
        var attempts = 0
        for _ in 0..<10 {
            attempts +=
                AgentReducer.step(&state, observe(.virtual(specs), active: true))
                .filter { $0 == .configureAsMain }.count
        }
        #expect(attempts == AgentState.maximumMainAttempts)
    }

    @Test func triesAgainOnceTheDisplaysHaveBeenMain() {
        var state = AgentState()
        created(&state)
        _ = AgentReducer.step(&state, observe(.virtual(specs), active: true, mainIsVirtual: true))
        #expect(
            AgentReducer.step(&state, observe(.virtual(specs), active: true)) == [.configureAsMain])
    }

    @Test func doesNotTakeSleepingDisplaysForAFailure() {
        var state = AgentState()
        created(&state)
        _ = AgentReducer.step(&state, observe(.virtual(specs), active: true, mainIsVirtual: true))
        #expect(AgentReducer.step(&state, observe(.virtual(specs), active: false)).isEmpty)
        #expect(AgentReducer.step(&state, .deadlineExpired).isEmpty)
        #expect(state.specs == specs)
    }

    @Test func givesUpDisplaysThatNeverCameOnlineUntilANewSituation() {
        var state = AgentState()
        created(&state)
        _ = AgentReducer.step(&state, observe(.virtual(specs)))
        #expect(AgentReducer.step(&state, .deadlineExpired) == [.release])
        #expect(AgentReducer.step(&state, observe(.virtual(specs))).isEmpty)
        _ = AgentReducer.step(&state, .retryAllowed)
        #expect(
            AgentReducer.step(&state, observe(.virtual(specs))) == [
                .cancelDeadline, .create(specs),
            ])
    }

    @Test func doesNotRetryAFailedCreationUntilANewSituation() {
        var state = AgentState()
        _ = AgentReducer.step(&state, observe(.virtual(specs)))
        _ = AgentReducer.step(&state, .created(false))
        #expect(AgentReducer.step(&state, observe(.virtual(specs))).isEmpty)
        _ = AgentReducer.step(&state, .retryAllowed)
        #expect(
            AgentReducer.step(&state, observe(.virtual(specs))) == [
                .cancelDeadline, .create(specs),
            ])
    }

    @Test func makesTheMonitorMainBeforeReleasing() {
        var state = AgentState()
        created(&state)
        #expect(
            AgentReducer.step(&state, observe(.release(.physicalMonitor(4))))
                == [.cancelDeadline, .makeMain(4), .release])
        #expect(AgentReducer.step(&state, observe(.release(.physicalMonitor(4)))).isEmpty)
    }

    @Test func releasesWhenLeavingTheConsole() {
        var state = AgentState()
        created(&state)
        #expect(
            AgentReducer.step(&state, observe(.release(.notAtConsole))) == [
                .cancelDeadline, .release,
            ])
    }

    @Test func recreatesForChangedSettings() {
        var state = AgentState()
        created(&state)
        let changed = [DisplaySettings.defaultMain, DisplaySettings.defaultSecondary]
        #expect(
            AgentReducer.step(&state, observe(.virtual(changed))) == [
                .cancelDeadline, .create(changed),
            ])
    }

    @Test func recreatesDisplaysThatMacOSEnded() {
        var state = AgentState()
        created(&state)
        _ = AgentReducer.step(&state, observe(.virtual(specs), active: true))
        #expect(AgentReducer.step(&state, .terminatedBySystem) == [.cancelDeadline, .release])
        #expect(
            AgentReducer.step(&state, observe(.virtual(specs))) == [
                .cancelDeadline, .create(specs),
            ])
    }

    @Test func ignoresATerminationWithoutDisplays() {
        var state = AgentState()
        #expect(AgentReducer.step(&state, .terminatedBySystem).isEmpty)
    }
}

struct AgentReducerRetryTests {
    private let specs = [DisplaySettings.defaultMain]

    private func observe(_ desired: DesiredDisplays, active: Bool = false) -> AgentEvent {
        .observed(AgentObservation(desired: desired, allActive: active, mainIsVirtual: false))
    }

    private func waiting() -> AgentState {
        var state = AgentState()
        _ = AgentReducer.step(&state, observe(.virtual(specs)))
        _ = AgentReducer.step(&state, .created(true))
        _ = AgentReducer.step(&state, observe(.virtual(specs)))
        return state
    }

    @Test func remakesDisplaysThatWereWaitingWhenTheSituationChanges() {
        var state = waiting()
        #expect(AgentReducer.step(&state, .retryAllowed) == [.cancelDeadline, .release])
        #expect(AgentReducer.step(&state, .deadlineExpired).isEmpty)
        #expect(
            AgentReducer.step(&state, observe(.virtual(specs)))
                == [.cancelDeadline, .create(specs)])
    }

    @Test func remakesDisplaysCreatedJustBeforeTheSituationChanged() {
        var state = AgentState()
        _ = AgentReducer.step(&state, observe(.virtual(specs)))
        _ = AgentReducer.step(&state, .created(true))
        #expect(AgentReducer.step(&state, .retryAllowed) == [.cancelDeadline, .release])
        #expect(
            AgentReducer.step(&state, observe(.virtual(specs)))
                == [.cancelDeadline, .create(specs)])
    }

    @Test func givesUpDisplaysThatMacOSEndsBeforeTheyCameOnline() {
        var state = waiting()
        #expect(AgentReducer.step(&state, .terminatedBySystem) == [.cancelDeadline, .release])
        #expect(AgentReducer.step(&state, observe(.virtual(specs))).isEmpty)
    }

    @Test func stopsRecreatingDisplaysThatMacOSKeepsEnding() {
        var state = waiting()
        _ = AgentReducer.step(&state, observe(.virtual(specs), active: true))
        _ = AgentReducer.step(&state, .terminatedBySystem)
        #expect(
            AgentReducer.step(&state, observe(.virtual(specs)))
                == [.cancelDeadline, .create(specs)])
        _ = AgentReducer.step(&state, .created(true))
        _ = AgentReducer.step(&state, observe(.virtual(specs), active: true))
        _ = AgentReducer.step(&state, .terminatedBySystem)
        #expect(AgentReducer.step(&state, observe(.virtual(specs))).isEmpty)
        _ = AgentReducer.step(&state, .retryAllowed)
        #expect(
            AgentReducer.step(&state, observe(.virtual(specs)))
                == [.cancelDeadline, .create(specs)])
    }

    @Test func triesToMakeMainAgainAfterANewSituation() {
        var state = waiting()
        for _ in 0..<AgentState.maximumMainAttempts {
            _ = AgentReducer.step(&state, observe(.virtual(specs), active: true))
        }
        #expect(AgentReducer.step(&state, observe(.virtual(specs), active: true)).isEmpty)
        _ = AgentReducer.step(&state, .retryAllowed)
        #expect(
            AgentReducer.step(&state, observe(.virtual(specs), active: true)) == [.configureAsMain])
    }

    @Test func releaseClearsAnEarlierFailure() {
        var state = AgentState()
        _ = AgentReducer.step(&state, observe(.virtual(specs)))
        _ = AgentReducer.step(&state, .created(false))
        #expect(AgentReducer.step(&state, observe(.release(.unavailable))).isEmpty)
        #expect(
            AgentReducer.step(&state, observe(.virtual(specs)))
                == [.cancelDeadline, .create(specs)])
    }

    @Test func triesAFailedCreationAgainWhenTheDisplaysChange() {
        var state = AgentState()
        _ = AgentReducer.step(&state, observe(.virtual(specs)))
        _ = AgentReducer.step(&state, .created(false))
        #expect(AgentReducer.step(&state, observe(.virtual(specs))).isEmpty)
        #expect(AgentReducer.step(&state, .displaysChanged).isEmpty)
        #expect(
            AgentReducer.step(&state, observe(.virtual(specs)))
                == [.cancelDeadline, .create(specs)])
    }

    @Test func boundsTheCreationsTriedWhenTheDisplaysChange() {
        var state = AgentState()
        var creations = 0
        for _ in 0..<10 {
            if AgentReducer.step(&state, observe(.virtual(specs))).contains(.create(specs)) {
                creations += 1
                _ = AgentReducer.step(&state, .created(false))
            }
            _ = AgentReducer.step(&state, .displaysChanged)
        }
        #expect(creations == AgentState.maximumCreationFailures)
        _ = AgentReducer.step(&state, .retryAllowed)
        let renewed = AgentReducer.step(&state, observe(.virtual(specs)))
        #expect(renewed.contains(.create(specs)))
    }

    @Test func doesNotTakeADisplayChangeForARetryAfterOtherFailures() {
        var state = waiting()
        _ = AgentReducer.step(&state, .deadlineExpired)
        _ = AgentReducer.step(&state, .displaysChanged)
        #expect(AgentReducer.step(&state, observe(.virtual(specs))).isEmpty)
    }

    @Test func ignoresADisplayChangeWithoutAFailedCreation() {
        var state = waiting()
        let before = state
        #expect(AgentReducer.step(&state, .displaysChanged).isEmpty)
        #expect(state == before)
    }
}
