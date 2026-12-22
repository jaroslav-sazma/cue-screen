import Testing

struct MonitorSettlingTests {
    private let virtual = DesiredDisplays.virtual([DisplaySettings.defaultMain])
    private let monitor = DesiredDisplays.release(.physicalMonitor(2))

    @Test func appliesTheFirstDecisionAtOnce() {
        var settling = MonitorSettling()
        let result = settling.filter(virtual)
        #expect(result.desired == virtual)
        #expect(result.timer == nil)
    }

    @Test func takesAMonitorThatAppearsAtOnce() {
        var settling = MonitorSettling()
        _ = settling.filter(virtual)
        let result = settling.filter(monitor)
        #expect(result.desired == monitor)
        #expect(result.timer == nil)
    }

    @Test func bringsTheVirtualDisplaysBackOnlyAfterTheDelay() {
        var settling = MonitorSettling()
        _ = settling.filter(monitor)
        let first = settling.filter(virtual)
        #expect(first.desired == monitor)
        #expect(first.timer == .arm)
        let second = settling.filter(virtual)
        #expect(second.desired == monitor)
        #expect(second.timer == nil)
        settling.expire()
        let settled = settling.filter(virtual)
        #expect(settled.desired == virtual)
        #expect(settled.timer == nil)
    }

    @Test func ignoresAMonitorThatVanishesForAMoment() {
        var settling = MonitorSettling()
        _ = settling.filter(monitor)
        let gone = settling.filter(virtual)
        #expect(gone.timer == .arm)
        let back = settling.filter(monitor)
        #expect(back.desired == monitor)
        #expect(back.timer == .cancel)
        settling.expire()
        let goneAgain = settling.filter(virtual)
        #expect(goneAgain.timer == .arm)
    }

    @Test func appliesOtherChangesWhileWaitingAtOnce() {
        var settling = MonitorSettling()
        _ = settling.filter(monitor)
        _ = settling.filter(virtual)
        let away = settling.filter(.release(.notAtConsole))
        #expect(away.desired == .release(.notAtConsole))
        #expect(away.timer == .cancel)
        let back = settling.filter(virtual)
        #expect(back.desired == virtual)
        #expect(back.timer == nil)
    }

    @Test func doesNotCarryAnExpiryOverToTheNextDeparture() {
        var settling = MonitorSettling()
        _ = settling.filter(monitor)
        _ = settling.filter(virtual)
        settling.expire()
        _ = settling.filter(monitor)
        let next = settling.filter(virtual)
        #expect(next.timer == .arm)
    }

    @Test func appliesAnotherMonitorWhileWaitingAtOnce() {
        var settling = MonitorSettling()
        _ = settling.filter(monitor)
        _ = settling.filter(virtual)
        let other = settling.filter(.release(.physicalMonitor(3)))
        #expect(other.desired == .release(.physicalMonitor(3)))
        #expect(other.timer == .cancel)
    }

    @Test func holdsChangedSizesUntilTheDelayIsOver() {
        let larger = DesiredDisplays.virtual([
            VirtualDisplaySpec(widthPoints: 1920, heightPoints: 1080, scale: 2)
        ])
        var settling = MonitorSettling()
        _ = settling.filter(monitor)
        _ = settling.filter(virtual)
        let held = settling.filter(larger)
        #expect(held.desired == monitor)
        #expect(held.timer == nil)
        settling.expire()
        let settled = settling.filter(larger)
        #expect(settled.desired == larger)
    }

    @Test func ignoresAnExpiryWithoutAWait() {
        var settling = MonitorSettling()
        _ = settling.filter(monitor)
        settling.expire()
        let gone = settling.filter(virtual)
        #expect(gone.desired == monitor)
        #expect(gone.timer == .arm)
    }
}
