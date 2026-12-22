import Testing

private let here = FramebufferPoint(x: 100, y: 200)

private func trackpad(
    _ phase: GesturePhase, dx: Int64 = 0, dy: Int64 = 0, momentum: MomentumPhase = .none
) -> ScrollFields {
    ScrollFields(
        lines: (dy / 10, dx / 10, 0), fixedLines: (Double(dy) / 10, Double(dx) / 10, 0),
        points: (dy, dx, 0), phase: phase.rawValue, momentum: momentum.rawValue,
        continuous: true, invertedFromDevice: true)
}

private func step(_ action: ScrollAction) -> ScrollStep? {
    if case .step(let step) = action { step } else { nil }
}

struct ScrollFieldsTests {
    @Test func theFieldsGoAsMacOSReportsThemHorizontalFirst() {
        let fields = ScrollFields(
            lines: (2, -3, 1), fixedLines: (2.5, -3.25, 0), points: (25, -32, 0), phase: 2,
            momentum: 0, count: 4, continuous: true, instantMouser: true,
            invertedFromDevice: true)
        let event = ScrollEvent(fields, at: here)
        #expect(event.lines == [-3, 2, 1])
        let fixed: [Int32] = [-212_992, 163_840, 0]
        #expect(event.fixedLines == fixed, "-3.25 and 2.5 lines in 16.16")
        #expect(event.points == [-32, 25, 0])
        #expect(event.phase == .changed)
        #expect(event.momentum == .none)
        #expect(event.count == 4)
        #expect(event.flags == 0x07)
        #expect(event.point == here)
    }

    @Test func outOfRangeValuesAreClampedNotWrapped() {
        let fields = ScrollFields(
            lines: (100_000, -100_000, 0), fixedLines: (1e9, -.infinity, .nan),
            points: (Int64.max, Int64.min, 0), phase: 3, momentum: 9)
        let event = ScrollEvent(fields, at: here)
        #expect(event.lines == [Int16.min, Int16.max, 0])
        #expect(event.fixedLines == [0, Int32.max, 0])
        #expect(event.points == [Int32.min, Int32.max, 0])
        #expect(event.phase == .none, "not a phase of macOS")
        #expect(event.momentum == .none)
    }

    @Test func appKitPhasesBecomeMacOSPhases() {
        #expect(GesturePhase(eventPhase: 0) == .none)
        #expect(GesturePhase(eventPhase: 0x01) == .began)
        #expect(GesturePhase(eventPhase: 0x02) == .changed, "stationary")
        #expect(GesturePhase(eventPhase: 0x04) == .changed)
        #expect(GesturePhase(eventPhase: 0x08) == .ended)
        #expect(GesturePhase(eventPhase: 0x10) == .cancelled)
        #expect(GesturePhase(eventPhase: 0x20) == .mayBegin)
        #expect(GesturePhase.ended.rawValue == 4 && GesturePhase.mayBegin.rawValue == 128)
    }
}

struct ScrollCoalescingTests {
    @Test func scrollsOfOneStretchSumUp() {
        let first = ScrollEvent(trackpad(.changed, dx: 3, dy: 40), at: here)
        let second = ScrollEvent(
            trackpad(.changed, dx: -1, dy: 25), at: FramebufferPoint(x: 1, y: 2))
        let sum = first.merged(with: second)
        #expect(sum?.points == [2, 65, 0])
        #expect(sum?.lines == [0, 6, 0])
        #expect(sum?.point == FramebufferPoint(x: 1, y: 2), "at the latest position")
        let momentum = ScrollEvent(trackpad(.none, dy: 10, momentum: .changed), at: here)
        #expect(momentum.merged(with: momentum)?.points == [0, 20, 0])
        var wheel = ScrollEvent()
        wheel.lines = [0, Int16.max - 1, 0]
        #expect(wheel.merged(with: wheel)?.lines == [0, Int16.max, 0], "clamped")
    }

    @Test func phasesAreNeverMergedAway() {
        let began = ScrollEvent(trackpad(.began, dy: 5), at: here)
        let changed = ScrollEvent(trackpad(.changed, dy: 5), at: here)
        let ended = ScrollEvent(trackpad(.ended), at: here)
        let momentumBegan = ScrollEvent(trackpad(.none, dy: 5, momentum: .began), at: here)
        #expect(began.merged(with: changed) == nil)
        #expect(changed.merged(with: ended) == nil)
        #expect(changed.merged(with: momentumBegan) == nil)
        #expect(momentumBegan.merged(with: momentumBegan) == nil)
        let gesture = ScrollStep(event: changed, gesture: true)
        let plain = ScrollStep(event: changed, gesture: false)
        #expect(gesture.merged(with: plain) == nil)
        #expect(gesture.merged(with: gesture)?.event.points == [0, 10, 0])
    }
}

struct ScrollInputTests {
    @Test func aTrackpadGestureIsWrappedInAGestureSeries() {
        var input = ScrollInput()
        let began = input.actions(for: trackpad(.began, dy: 4), at: here)
        #expect(began.count == 2)
        #expect(began.first == .seriesBegin(here))
        #expect(step(began[1])?.gesture == true)
        let changed = input.actions(for: trackpad(.changed, dy: 8), at: here)
        #expect(changed.count == 1 && step(changed[0])?.gesture == true)
        let ended = input.actions(for: trackpad(.ended), at: here)
        #expect(ended.count == 2)
        #expect(step(ended[0])?.event.phase == .ended)
        #expect(ended[1] == .seriesEnd(here))
        let momentum = input.actions(for: trackpad(.none, dy: 20, momentum: .began), at: here)
        #expect(momentum.count == 1 && step(momentum[0])?.gesture == false)
    }

    @Test func aWheelGoesAloneAndEndsAnOpenSeries() {
        var input = ScrollInput()
        _ = input.actions(for: trackpad(.began, dy: 4), at: here)
        var wheel = ScrollFields()
        wheel.lines = (-3, 1, 0)
        wheel.points = (-30, 10, 0)
        let actions = input.actions(for: wheel, at: here)
        #expect(actions.first == .seriesEnd(here))
        #expect(step(actions[1])?.event.points == [10, -30, 0], "a wheel keeps both axes")
        #expect(step(actions[1])?.gesture == false)
        #expect(!input.inSeries)
    }

    @Test func aGestureThatBeginsAgainOpensNoSecondSeries() {
        var input = ScrollInput()
        _ = input.actions(for: trackpad(.began, dy: 4), at: here)
        let again = input.actions(for: trackpad(.began, dy: 6), at: here)
        #expect(again.count == 1, "the series is still open")
        #expect(step(again[0])?.gesture == true)
        #expect(input.inSeries)
    }

    @Test func aGestureKeepsToTheAxisOfItsFirstMove() {
        var input = ScrollInput()
        let first = input.actions(for: trackpad(.began, dx: -12, dy: 5), at: here)
        #expect(step(first[1])?.event.points == [-12, 0, 0])
        #expect(input.axis == .horizontal)
        let drift = input.actions(for: trackpad(.changed, dx: -2, dy: 9), at: here)
        #expect(step(drift[0])?.event.points == [-2, 0, 0], "a step sideways stays sideways")
        #expect(step(drift[0])?.event.lines == [0, 0, 0])
        #expect(step(drift[0])?.event.fixedLines[1] == 0)
        _ = input.actions(for: trackpad(.ended), at: here)
        let coast = input.actions(for: trackpad(.none, dx: -30, dy: 4, momentum: .began), at: here)
        #expect(step(coast[0])?.event.points == [-30, 0, 0], "the momentum keeps the axis")
        _ = input.actions(for: trackpad(.none, momentum: .ended), at: here)
        #expect(input.axis == nil)
        let next = input.actions(for: trackpad(.began, dx: 3, dy: 3), at: here)
        #expect(step(next[1])?.event.points == [0, 3, 0], "a tie goes vertical")
    }

    @Test func theMomentumAfterTheEndKeepsTheAxisOutsideTheSeries() {
        var input = ScrollInput()
        _ = input.actions(for: trackpad(.began, dx: 0, dy: -9), at: here)
        let ended = input.actions(for: trackpad(.ended), at: here)
        #expect(ended.last == .seriesEnd(here))
        let began = input.actions(for: trackpad(.none, dx: 6, dy: -20, momentum: .began), at: here)
        #expect(began.count == 1, "no series of its own")
        #expect(step(began[0])?.gesture == false)
        #expect(step(began[0])?.event.points == [0, -20, 0])
        let coasting = input.actions(
            for: trackpad(.none, dx: 30, dy: -2, momentum: .changed), at: here)
        #expect(step(coasting[0])?.event.points == [0, -2, 0], "still vertical")
        #expect(input.axis == .vertical)
        #expect(!input.inSeries)
    }

    @Test func aClickOrAnotherGestureEndsAnOpenSeries() {
        var input = ScrollInput()
        #expect(input.endSeries(at: here).isEmpty, "no series open")
        _ = input.actions(for: trackpad(.began, dy: 4), at: here)
        let other = FramebufferPoint(x: 7, y: 8)
        #expect(input.endSeries(at: other) == [.seriesEnd(other)])
        #expect(!input.inSeries)
        #expect(input.endSeries(at: other).isEmpty)
        let more = input.actions(for: trackpad(.changed, dy: 4), at: here)
        #expect(more.count == 1 && step(more[0])?.gesture == false, "the rest goes plain")
        let ended = input.actions(for: trackpad(.ended), at: here)
        #expect(ended.count == 1, "no second end")
    }

    @Test func aGestureThatStartsWithoutMovingWaitsForItsFirstMove() {
        var input = ScrollInput()
        _ = input.actions(for: trackpad(.mayBegin), at: here)
        _ = input.actions(for: trackpad(.began), at: here)
        #expect(input.axis == nil)
        let move = input.actions(for: trackpad(.changed, dx: 0, dy: -7), at: here)
        #expect(step(move[0])?.event.points == [0, -7, 0])
        #expect(input.axis == .vertical)
    }
}

struct WheelBitsTests {
    @Test func eachLineIsAPressAndReleaseOfItsBit() {
        #expect(WheelBits.masks(lines: 2, buttons: 0) == [0x08, 0, 0x08, 0], "up")
        #expect(WheelBits.masks(lines: -1, buttons: 0) == [0x10, 0], "down")
        #expect(WheelBits.masks(lines: 0, buttons: 0).isEmpty)
        #expect(WheelBits.masks(lines: Int16.min, buttons: 0).count == 20, "ten at most")
    }

    @Test func noneGoWhileAButtonIsHeld() {
        #expect(WheelBits.masks(lines: 3, buttons: PointerButton.left.rawValue).isEmpty)
        #expect(WheelBits.masks(lines: -3, buttons: PointerButton.right.rawValue).isEmpty)
    }

    @Test func stepsHeldWithOtherButtonsAreNotSummed() {
        let changed = ScrollEvent(trackpad(.changed, dy: 5), at: here)
        let free = ScrollStep(event: changed, gesture: false)
        let dragging = ScrollStep(event: changed, gesture: false, buttons: 0x01)
        #expect(free.merged(with: dragging) == nil)
        #expect(dragging.merged(with: dragging)?.buttons == 0x01)
    }
}
