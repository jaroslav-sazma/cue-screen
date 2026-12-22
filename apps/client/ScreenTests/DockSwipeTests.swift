import Testing

private func swipe(
    _ phase: GesturePhase, motion: Int64 = DockSwipeField.horizontal, progress: Double = 0,
    velocityX: Double = 0, velocityY: Double = 0
) -> DockSwipeEvent {
    DockSwipeEvent(
        eventType: DockSwipeField.dockControlEvent, hidType: DockSwipeField.dockSwipe,
        phase: Int64(phase.rawValue), motion: motion, progress: progress, velocityX: velocityX,
        velocityY: velocityY)
}

private let companion = DockSwipeEvent(eventType: DockSwipeField.gestureEvent)

private func expect(
    _ tracker: inout DockSwipeTracker, _ event: DockSwipeEvent, _ verdict: DockSwipeVerdict,
    _ direction: DockSwipeDirection? = nil, _ comment: Comment? = nil,
    sourceLocation: SourceLocation = #_sourceLocation
) {
    let (actual, swiped) = tracker.handle(event)
    #expect(actual == verdict, comment, sourceLocation: sourceLocation)
    #expect(swiped == direction, comment, sourceLocation: sourceLocation)
}

struct DockSwipeTests {
    @Test func theFieldNumbersAreThoseInstantSpaceSwitcherReads() {
        #expect(DockSwipeField.eventType == 55)
        #expect(DockSwipeField.hidType == 110)
        #expect(DockSwipeField.motion == 123)
        #expect(DockSwipeField.progress == 124)
        #expect(DockSwipeField.velocityX == 129 && DockSwipeField.velocityY == 130)
        #expect(DockSwipeField.phase == 132)
        #expect(DockSwipeField.dockSwipe == 23)
    }

    @Test func aSwipeIsTheMacsFromItsBeginningAndDecidedWhenTheFingersLift() {
        var tracker = DockSwipeTracker()
        expect(&tracker, companion, .pass, nil, "no swipe yet")
        expect(&tracker, swipe(.began), .swallow)
        expect(&tracker, companion, .swallow)
        expect(&tracker, swipe(.changed), .swallow)
        expect(&tracker, swipe(.changed, progress: -0.02), .swallow)
        expect(&tracker, swipe(.changed, progress: -0.3), .swallow)
        expect(&tracker, swipe(.ended, velocityX: -400), .passZeroed, .left)
        #expect(!tracker.tracking)
        expect(&tracker, companion, .pass)
    }

    @Test func aSwipeSwungBackGoesNowhere() {
        var tracker = DockSwipeTracker()
        expect(&tracker, swipe(.began), .swallow)
        expect(&tracker, swipe(.changed, progress: -0.3), .swallow)
        expect(&tracker, swipe(.ended, velocityX: 200), .passZeroed, nil, "moving back at the lift")
        expect(&tracker, swipe(.began), .swallow)
        expect(&tracker, swipe(.changed, progress: 0.4), .swallow)
        expect(&tracker, swipe(.ended), .passZeroed, .right, "held still at the lift")
    }

    @Test func eachDirectionAndItsKey() {
        #expect(DockSwipeDirection.of(motion: DockSwipeField.horizontal, value: -1) == .left)
        #expect(DockSwipeDirection.of(motion: DockSwipeField.horizontal, value: 1) == .right)
        #expect(DockSwipeDirection.of(motion: DockSwipeField.vertical, value: -1) == .up)
        #expect(DockSwipeDirection.of(motion: DockSwipeField.vertical, value: 1) == .down)
        #expect(DockSwipeDirection.of(motion: 3, value: 1) == nil)
        #expect(DockSwipeDirection.of(motion: DockSwipeField.vertical, value: .nan) == nil)
    }

    @Test func withNaturalScrollingTheEventIsTakenAsItComes() {
        func key(_ direction: DockSwipeDirection) -> UInt32? {
            direction.keysym(naturalScrolling: true)
        }
        #expect(key(.up) == Keysym.up, "Mission Control")
        #expect(key(.left) == Keysym.left)
        #expect(key(.right) == Keysym.right)
        #expect(key(.down) == nil)
    }

    @Test func withoutNaturalScrollingOnlyTheVerticalSwipeIsReadBack() {
        func key(_ direction: DockSwipeDirection) -> UInt32? {
            direction.keysym(naturalScrolling: false)
        }
        #expect(key(.down) == Keysym.up, "the fingers went up: Mission Control")
        #expect(key(.left) == Keysym.left, "the spaces turn with the setting, as the Dock's do")
        #expect(key(.right) == Keysym.right)
        #expect(key(.up) == nil)
    }

    @Test func aQuickFlickIsDecidedByItsVelocity() {
        var tracker = DockSwipeTracker()
        expect(&tracker, swipe(.began, motion: DockSwipeField.vertical), .swallow)
        expect(
            &tracker, swipe(.ended, motion: DockSwipeField.vertical, velocityX: 5, velocityY: -80),
            .passZeroed, .up)
    }

    @Test func aCancelledSwipeSendsNothing() {
        var tracker = DockSwipeTracker()
        expect(&tracker, swipe(.began), .swallow)
        expect(&tracker, swipe(.changed, progress: -0.5), .swallow)
        expect(&tracker, swipe(.cancelled, velocityX: -300), .passZeroed)
        #expect(!tracker.tracking)
        expect(&tracker, companion, .pass)
    }

    @Test func aMotionLeftOutAtTheBeginningIsTakenFromLaterEvents() {
        var tracker = DockSwipeTracker()
        expect(&tracker, swipe(.began, motion: 0), .pass, nil, "undecided: the Dock's for now")
        expect(&tracker, companion, .pass)
        expect(&tracker, swipe(.changed, motion: DockSwipeField.vertical, progress: -0.2), .swallow)
        expect(&tracker, companion, .swallow)
        expect(&tracker, swipe(.ended, motion: 0), .passZeroed, .up)
    }

    @Test func aPinchAndAnEdgeSwipeStayWithTheDock() {
        for motion: Int64 in [3, 7, 14] {
            var tracker = DockSwipeTracker()
            expect(&tracker, swipe(.began, motion: motion), .pass, nil, "motion \(motion)")
            expect(&tracker, companion, .pass)
            expect(&tracker, swipe(.changed, motion: motion, progress: -0.5), .pass)
            expect(&tracker, swipe(.ended, motion: motion, velocityX: -300), .pass)
            #expect(!tracker.tracking)
        }
        var tracker = DockSwipeTracker()
        expect(&tracker, swipe(.began, motion: 0), .pass)
        expect(&tracker, swipe(.changed, motion: 3, progress: 0.2), .pass, nil, "decided: a pinch")
        expect(&tracker, swipe(.changed, motion: DockSwipeField.horizontal), .pass)
        expect(&tracker, swipe(.ended, motion: 3), .pass)
    }

    @Test func aSwipeCutOffByTheTapBeingTurnedOffEndsAtTheDockWithNoDistance() {
        var tracker = DockSwipeTracker()
        expect(&tracker, swipe(.began), .swallow)
        expect(&tracker, swipe(.changed, progress: -0.3), .swallow)
        tracker.reset()
        expect(&tracker, companion, .pass)
        expect(&tracker, swipe(.changed, progress: -0.4), .pass)
        expect(&tracker, swipe(.ended, velocityX: -500), .passZeroed, nil, "no swipe for anyone")
        expect(&tracker, swipe(.ended, velocityX: -500), .pass, nil, "only the one that follows")
        tracker.reset()
        expect(&tracker, swipe(.ended), .pass, nil, "nothing was the Mac's")
    }

    @Test func aSwipeDownIsTakenButSendsNothing() {
        var tracker = DockSwipeTracker()
        expect(&tracker, swipe(.began, motion: DockSwipeField.vertical), .swallow)
        expect(&tracker, swipe(.changed, motion: DockSwipeField.vertical, progress: 0.4), .swallow)
        let (verdict, direction) = tracker.handle(
            swipe(.ended, motion: DockSwipeField.vertical, velocityY: 90))
        #expect(verdict == .passZeroed)
        #expect(direction == .down)
        #expect(direction?.keysym(naturalScrolling: true) == nil)
        #expect(DockSwipeDirection.up.keysym(naturalScrolling: false) == nil, "fingers down")
    }

    @Test func aSwipeThatBeganBeforeTheTapStaysWithTheDock() {
        var tracker = DockSwipeTracker()
        expect(&tracker, swipe(.changed, progress: -0.5), .pass)
        expect(&tracker, swipe(.ended, velocityX: -100), .pass)
    }

    @Test func otherEventsPass() {
        var tracker = DockSwipeTracker()
        expect(&tracker, swipe(.began), .swallow)
        var other = swipe(.changed, progress: -1)
        other.hidType = 6
        expect(&tracker, other, .pass)
        other = swipe(.changed, progress: -1)
        other.eventType = 22
        expect(&tracker, other, .pass)
        tracker.reset()
        expect(&tracker, companion, .pass)
    }
}
