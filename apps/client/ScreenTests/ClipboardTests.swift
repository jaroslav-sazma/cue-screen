import Testing

struct ClipboardFlavorsTests {
    @Test func onlyKnownFlavoursTravelInTheirOrder() {
        let types = [
            "public.html", "com.apple.webarchive", "public.utf8-plain-text", "public.html",
            "dyn.ah62d4rv4gu8y63n2nuuhg5pbsm4ca6dbsr4gnkduqf31k3pcr7u1e3basv61a3k",
        ]
        #expect(ClipboardFlavors.outgoing(types) == ["public.html", "public.utf8-plain-text"])
        #expect(
            ClipboardFlavors.incoming(["public.png", "public.tiff", "public.jpeg"]) == [
                "public.png", "public.tiff",
            ])
    }

    @Test func aPasswordAFleetingOrAGeneratedCopyStaysHere() {
        for marker in ClipboardFlavors.markers {
            #expect(ClipboardFlavors.outgoing(["public.utf8-plain-text", marker]).isEmpty)
            #expect(ClipboardFlavors.incoming([marker, "public.utf8-plain-text"]).isEmpty)
        }
    }

    @Test func aLinkToALocalFileDoesNotTravel() {
        let finder = ["public.file-url", "public.url", "public.utf8-plain-text"]
        #expect(ClipboardFlavors.outgoing(finder) == ["public.utf8-plain-text"])
        #expect(ClipboardFlavors.outgoing(["public.url"]) == ["public.url"])
    }

    @Test func flavoursPastTheLimitsAreLeftOut() {
        let big = ClipboardFlavors.maxFlavorBytes
        let kept = ClipboardFlavors.fitting([
            ("public.utf8-plain-text", 10), ("public.tiff", big + 1), ("public.png", big),
            ("public.rtf", big), ("public.html", 1),
        ])
        #expect(kept == ["public.utf8-plain-text", "public.png", "public.html"])
    }
}

struct ClipboardSyncTests {
    private let text = "public.utf8-plain-text"
    private let png = "public.png"

    private func sync() -> ClipboardSync {
        ClipboardSync(token: "abc", enabled: true)
    }

    @Test func aLocalCopyIsPromisedOnceWithTheSessionsOrigin() {
        var sync = sync()
        let first = sync.localPasteboard(changeCount: 7, types: [text], writtenHere: false, now: 0)
        #expect(first == .promise([text, "app.cue.screen.origin.abc"]))
        #expect(
            sync.localPasteboard(changeCount: 7, types: [text], writtenHere: false, now: 5) == .none
        )
        #expect(sync.macWantsData(changeCount: 7) == .sendData([text]))
        #expect(sync.macWantsData(changeCount: 8) == .withdraw)
    }

    @Test func whatTheSessionWroteHereIsNotOfferedBack() {
        var sync = sync()
        #expect(
            sync.localPasteboard(changeCount: 3, types: [text], writtenHere: true, now: 0) == .none)
        #expect(sync.macWantsData(changeCount: 3) == .none)
    }

    @Test func aPromiseNoLongerHeldIsWithdrawnSoThatTheMacStopsWaiting() {
        var sync = sync()
        _ = sync.localPasteboard(changeCount: 1, types: [text], writtenHere: false, now: 0)
        let concealed = [text, "org.nspasteboard.ConcealedType"]
        #expect(
            sync.localPasteboard(changeCount: 2, types: concealed, writtenHere: false, now: 1)
                == .none)
        #expect(sync.macWantsData(changeCount: 2) == .withdraw)
        sync.setEnabled(false)
        #expect(sync.macWantsData(changeCount: 2) == .withdraw)
    }

    @Test func aConcealedCopyIsNeverPromised() {
        var sync = sync()
        let types = [text, "org.nspasteboard.ConcealedType"]
        #expect(
            sync.localPasteboard(changeCount: 1, types: types, writtenHere: false, now: 0) == .none)
        #expect(sync.macWantsData(changeCount: 1) == .none)
    }

    @Test func theMacsAnnouncementOfOurOwnPromiseIsIgnored() {
        var sync = sync()
        _ = sync.localPasteboard(changeCount: 1, types: [text], writtenHere: false, now: 0)
        guard case .fetchList(let tag) = sync.macChanged() else {
            Issue.record("expected a fetch")
            return
        }
        let echo = sync.listReceived(
            tag: tag, names: [text, "app.cue.screen.origin.abc"], now: 30)
        #expect(echo == .none)
        #expect(sync.macWantsData(changeCount: 1) == .sendData([text]))
    }

    @Test func anEchoWithoutTheOriginIsRecognisedOnlyAtOnce() {
        var sync = sync()
        _ = sync.localPasteboard(changeCount: 1, types: [text], writtenHere: false, now: 0)
        let change = sync.macChanged()
        guard case .fetchList(let tag) = change else {
            Issue.record("expected a fetch")
            return
        }
        #expect(sync.listReceived(tag: tag, names: [text], now: 0.2) == .none)
        guard case .fetchList(let later) = sync.macChanged() else {
            Issue.record("expected a fetch")
            return
        }
        #expect(sync.listReceived(tag: later, names: [text], now: 0.4) == .offer([text]))
        #expect(sync.macWantsData(changeCount: 1) == .none)
    }

    @Test func aCopyOnTheMacIsOfferedHereAndNotSentBack() {
        var sync = sync()
        guard case .fetchList(let tag) = sync.macChanged() else {
            Issue.record("expected a fetch")
            return
        }
        #expect(sync.listReceived(tag: tag &+ 1, names: [text], now: 0) == .none)
        #expect(sync.listReceived(tag: tag, names: ["public.jpeg", png], now: 0) == .offer([png]))
        #expect(sync.listReceived(tag: tag, names: [png], now: 0) == .none)
        // The offer becomes change 9 of this Mac's pasteboard, which the session wrote.
        #expect(
            sync.localPasteboard(changeCount: 9, types: [png], writtenHere: true, now: 1) == .none)
    }

    @Test func aCopyOnTheMacOfNothingKnownLeavesThisMacAlone() {
        var sync = sync()
        guard case .fetchList(let tag) = sync.macChanged() else {
            Issue.record("expected a fetch")
            return
        }
        #expect(sync.listReceived(tag: tag, names: ["com.apple.finder.node"], now: 0) == .none)
    }

    @Test func aBackAndForthEndsAfterOneRoundTrip() {
        var sync = sync()
        var changeCount = 1
        var writtenHere = false
        var actions = 0
        for step in 0..<10 {
            let now = Double(step) * 10
            switch sync.localPasteboard(
                changeCount: changeCount, types: [text], writtenHere: writtenHere, now: now)
            {
            case .promise:
                actions += 1
                guard case .fetchList(let tag) = sync.macChanged() else { return }
                if case .offer = sync.listReceived(
                    tag: tag, names: [text, sync.origin], now: now + 0.1)
                {
                    changeCount += 1
                    writtenHere = true
                }
            default:
                break
            }
        }
        #expect(actions == 1)
    }

    @Test func turningItOffStopsEverythingAndOnPromisesAgain() {
        var sync = sync()
        _ = sync.localPasteboard(changeCount: 1, types: [text], writtenHere: false, now: 0)
        sync.setEnabled(false)
        #expect(sync.macChanged() == .none)
        #expect(sync.macWantsData(changeCount: 1) == .withdraw)
        #expect(
            sync.localPasteboard(changeCount: 2, types: [text], writtenHere: false, now: 1) == .none
        )
        sync.setEnabled(true)
        #expect(
            sync.localPasteboard(changeCount: 2, types: [text], writtenHere: false, now: 2)
                == .promise([text, sync.origin]))
    }

    @Test func tagsCountFromOne() {
        var sync = sync()
        var last: UInt32 = 0
        for _ in 0..<3 {
            last = sync.takeTag()
        }
        #expect(last == 3)
    }
}
