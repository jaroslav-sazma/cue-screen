import Testing

struct CoordinatorPolicyTests {
    private let monitor = OnlineDisplay(
        id: 2, identity: DisplayIdentity(vendor: 0x10ac, product: 0x4321, serial: 7))
    private let cueMain = OnlineDisplay(id: 9, identity: CueDisplayIdentity.identity(for: .main))
    private let fallback = OnlineDisplay(
        id: 7, identity: DisplayIdentity(vendor: 0x756e6b6e, product: 0x76697274, serial: 0))
    private let two = DisplaySettings(
        displayCount: 2, main: DisplaySettings.defaultMain,
        secondary: DisplaySettings.defaultSecondary)

    private func decide(
        atConsole: Bool = true,
        displays: [OnlineDisplay] = [],
        ownIDs: Set<UInt32> = [],
        settings: DisplaySettings = .default,
        available: Bool = true
    ) -> DesiredDisplays {
        CoordinatorPolicy.decide(
            atConsole: atConsole, displays: displays, ownIDs: ownIDs, settings: settings,
            virtualDisplaysAvailable: available)
    }

    @Test func createsTheConfiguredDisplaysWithoutAMonitor() {
        #expect(decide() == .virtual([DisplaySettings.defaultMain]))
        #expect(decide(settings: two) == .virtual(two.activeDisplays))
    }

    @Test func keepsItsOwnDisplays() {
        #expect(decide(displays: [cueMain]) == .virtual([DisplaySettings.defaultMain]))
    }

    @Test func givesWayToAPhysicalMonitor() {
        #expect(decide(displays: [cueMain, monitor]) == .release(.physicalMonitor(2)))
    }

    @Test func treatsTheSystemFallbackDisplayAsNoMonitor() {
        #expect(DisplayClassifier.classify(fallback) == .systemFallback)
        #expect(decide(displays: [fallback]) == .virtual([DisplaySettings.defaultMain]))
        #expect(decide(displays: [fallback, monitor]) == .release(.physicalMonitor(2)))
    }

    @Test func countsAnUnknownVendorWithAnotherModelAsAMonitor() {
        let other = OnlineDisplay(
            id: 5, identity: DisplayIdentity(vendor: 0x756e6b6e, product: 1, serial: 0))
        #expect(DisplayClassifier.classify(other) == .physical)
    }

    @Test func recognisesItsOwnDisplaysByIDWhateverTheirIdentity() {
        let ownButStrange = OnlineDisplay(
            id: 12, identity: DisplayIdentity(vendor: 1, product: 2, serial: 3))
        #expect(DisplayClassifier.classify(ownButStrange, ownIDs: [12]) == .cue)
        #expect(
            decide(displays: [ownButStrange], ownIDs: [12])
                == .virtual([DisplaySettings.defaultMain]))
    }

    @Test func actsOnlyAtTheConsoleWhateverElseHolds() {
        #expect(
            decide(atConsole: false, displays: [monitor], available: false)
                == .release(.notAtConsole))
    }

    @Test func doesNothingWithoutThePrivateAPIEvenWithAMonitor() {
        #expect(decide(displays: [monitor], available: false) == .release(.unavailable))
    }

    @Test func fallsBackToTheDefaultsForInvalidSettings() {
        let invalid = DisplaySettings(
            displayCount: 5, main: DisplaySettings.defaultMain,
            secondary: DisplaySettings.defaultSecondary)
        #expect(decide(settings: invalid) == .virtual(DisplaySettings.default.activeDisplays))
    }

    @Test func packsTheManufacturerCode() {
        #expect(CueDisplayIdentity.vendor == 0x0EA5)
        #expect(
            CueDisplayIdentity.role(of: CueDisplayIdentity.identity(for: .secondary)) == .secondary)
    }

    @Test func placesTheMainDisplayAtTheOrigin() {
        let specs = two.activeDisplays
        #expect(
            VirtualLayout.origins(for: specs) == [
                DisplayOrigin(x: 0, y: 0), DisplayOrigin(x: 1470, y: 0),
            ])
        #expect(VirtualLayout.totalWidth(of: specs) == 3390)
    }

    @Test func describesTheWantedDisplaysForTheLog() {
        let two = DesiredDisplays.virtual([
            VirtualDisplaySpec(widthPoints: 1470, heightPoints: 923, scale: 2),
            VirtualDisplaySpec(widthPoints: 1920, heightPoints: 1080, scale: 1),
        ])
        #expect(two.description == "virtual 1470×923@2x, 1920×1080@1x")
        #expect(DesiredDisplays.release(.notAtConsole).description == "release (notAtConsole)")
    }
}
