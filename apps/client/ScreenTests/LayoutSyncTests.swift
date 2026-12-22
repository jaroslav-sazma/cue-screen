import Testing

private let czech = "com.apple.keylayout.Czech"
private let abc = "com.apple.keylayout.ABC"

struct LayoutSyncTests {
    @Test func theLocalLayoutGoesWhenTheSessionStarts() {
        var sync = LayoutSync()
        let early = sync.localChanged(to: abc)
        #expect(early == nil, "nothing before the session streams")
        let started = sync.start(local: czech)
        #expect(started == czech)
        #expect(sync.sent == czech)
    }

    @Test func eachLocalChangeGoesOnce() {
        var sync = LayoutSync()
        _ = sync.start(local: czech)
        let changed = sync.localChanged(to: abc)
        #expect(changed == abc)
        let again = sync.localChanged(to: abc)
        #expect(again == nil, "an input method over the same layout")
        let back = sync.localChanged(to: czech)
        #expect(back == czech)
        let none = sync.localChanged(to: nil)
        #expect(none == nil)
    }

    @Test func aMacWithoutTheLayoutIsNotAskedAgain() {
        var sync = LayoutSync()
        _ = sync.start(local: czech)
        #expect(sync.macDiffers(abc), "the Mac kept its own")
        let same = sync.localChanged(to: czech)
        #expect(same == nil)
        #expect(sync.sent == czech)
        #expect(!sync.macDiffers(czech))
    }

    @Test func noLayoutNoRequest() {
        var sync = LayoutSync()
        let started = sync.start(local: nil)
        #expect(started == nil)
        #expect(!sync.macDiffers(abc), "nothing asked, nothing to differ from")
        let later = sync.localChanged(to: czech)
        #expect(later == czech)
    }
}

private let polish = "com.apple.keylayout.Polish"

struct LayoutRestoreTests {
    @Test func theMacsFirstReportIsWhatItGoesBackTo() {
        var sync = LayoutSync()
        sync.macReported(polish)
        _ = sync.start(local: czech)
        sync.macReported(czech)
        sync.macReported(abc)
        #expect(sync.macOriginal == polish, "later reports follow the switch")
        let restored = sync.end()
        #expect(restored == polish)
    }

    @Test func aReportAfterTheRequestCanBeTheOriginal() {
        var sync = LayoutSync()
        _ = sync.start(local: czech)
        sync.macReported(polish)
        sync.macReported(czech)
        let restored = sync.end()
        #expect(restored == polish)
    }

    @Test func aFirstReportOfWhatWasAskedForIsNotAnOriginal() {
        var sync = LayoutSync()
        _ = sync.start(local: czech)
        sync.macReported(czech)
        _ = sync.localChanged(to: abc)
        #expect(sync.macOriginal == nil, "it may be the switch itself")
        let restored = sync.end()
        #expect(restored == nil)
    }

    @Test func nothingGoesBackWhenTheMacHasItAlready() {
        var sync = LayoutSync()
        sync.macReported(czech)
        _ = sync.start(local: abc)
        _ = sync.localChanged(to: czech)
        let restored = sync.end()
        #expect(restored == nil, "the last request was the Mac's own")
    }

    @Test func nothingGoesBackWhenTheMacReportsItsOriginalAgain() {
        var sync = LayoutSync()
        sync.macReported(polish)
        _ = sync.start(local: czech)
        sync.macReported(czech)
        sync.macReported(polish)
        let restored = sync.end()
        #expect(restored == nil, "the Mac went back by itself")
    }

    @Test func aRequestLaterThanTheReportStillGoesBack() {
        var sync = LayoutSync()
        sync.macReported(polish)
        _ = sync.start(local: czech)
        sync.macReported(czech)
        sync.macReported(polish)
        _ = sync.localChanged(to: abc)
        let restored = sync.end()
        #expect(restored == polish, "the Mac may have switched since its last report")
    }

    @Test func nothingGoesBackWithoutAReportOrARequest() {
        var silent = LayoutSync()
        _ = silent.start(local: czech)
        let unknown = silent.end()
        #expect(unknown == nil, "the Mac never reported")

        var unasked = LayoutSync()
        unasked.macReported(polish)
        _ = unasked.start(local: nil)
        let untouched = unasked.end()
        #expect(untouched == nil, "the Mac was never switched")
    }

    @Test func theEndComesOnceAndNothingFollowsIt() {
        var sync = LayoutSync()
        sync.macReported(polish)
        _ = sync.start(local: czech)
        let first = sync.end()
        #expect(first == polish)
        let second = sync.end()
        #expect(second == nil)
        let later = sync.localChanged(to: abc)
        #expect(later == nil)
    }
}
