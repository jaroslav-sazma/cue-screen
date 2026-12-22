import Testing

struct DisplayStatusTests {
    private let monitor = OnlineDisplay(
        id: 2, identity: DisplayIdentity(vendor: 0x10ac, product: 0x4321, serial: 7))
    private let cueMain = OnlineDisplay(id: 9, identity: CueDisplayIdentity.identity(for: .main))
    private let cueSecondary = OnlineDisplay(
        id: 10, identity: CueDisplayIdentity.identity(for: .secondary))
    private let fallback = OnlineDisplay(
        id: 7,
        identity: DisplayIdentity(
            vendor: DisplayClassifier.systemFallbackVendor,
            product: DisplayClassifier.systemFallbackProduct, serial: 0))

    private func status(
        running: Bool = true, atConsole: Bool = true, _ displays: [OnlineDisplay]
    ) -> DisplayStatus {
        DisplayStatusEvaluator.status(
            agentRunning: running, atConsole: atConsole, displays: displays)
    }

    @Test func reportsAMissingAgentFirst() {
        #expect(status(running: false, atConsole: false, [monitor]) == .agentNotRunning)
    }

    @Test func reportsABackgroundSession() {
        #expect(status(atConsole: false, [cueMain]) == .notAtConsole)
    }

    @Test func reportsAMonitor() {
        #expect(status([monitor, cueMain]) == .monitorInUse)
    }

    @Test func countsTheVirtualDisplays() {
        #expect(status([cueMain, cueSecondary]) == .virtualDisplaysInUse(2))
    }

    @Test func reportsWhenNoVirtualDisplayIsInUse() {
        #expect(status([fallback]) == .noVirtualDisplay)
        #expect(status([]) == .noVirtualDisplay)
    }
}
