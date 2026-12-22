import Dispatch
import Testing

struct LockScreenWatchTests {
    @Test func aWaitEndsWhenAnotherThreadSeesTheLockScreen() {
        let watch = LockScreenWatch()
        let group = DispatchGroup()
        watch.join(group)
        DispatchQueue.global().async {
            watch.layoutArrived(lockScreen: false, offConsole: false)
            watch.layoutArrived(lockScreen: true, offConsole: false)
        }
        #expect(group.wait(timeout: .now() + 5) == .success)
        let shown = watch.settle()
        #expect(shown)
    }

    @Test func aWaitEndsWithTheConnectionUnconfirmed() {
        let watch = LockScreenWatch()
        let group = DispatchGroup()
        watch.join(group)
        DispatchQueue.global().async { watch.connectionEnded() }
        #expect(group.wait(timeout: .now() + 5) == .success)
        let shown = watch.settle()
        #expect(!shown)
    }

    @Test func aWaitThatTimesOutLeavesTheGroupWhenSettled() {
        let watch = LockScreenWatch()
        let group = DispatchGroup()
        watch.join(group)
        #expect(group.wait(timeout: .now() + 0.05) == .timedOut)
        let shown = watch.settle()
        #expect(!shown)
        #expect(group.wait(timeout: .now()) == .success)
        watch.layoutArrived(lockScreen: true, offConsole: false)
        let late = watch.settle()
        #expect(late, "a late lock screen leaves the group no second time")
    }

    @Test func aLockScreenShownAlreadyNeedsNoWait() {
        let watch = LockScreenWatch()
        watch.layoutArrived(lockScreen: true, offConsole: false)
        let group = DispatchGroup()
        watch.join(group)
        #expect(group.wait(timeout: .now()) == .success)
        let shown = watch.settle()
        #expect(shown)
    }

    @Test func offTheConsoleAnyLayoutAfterTheShortcutIsTheLockScreen() {
        let watch = LockScreenWatch()
        watch.layoutArrived(lockScreen: false, offConsole: true)
        let group = DispatchGroup()
        watch.join(group)
        #expect(group.wait(timeout: .now()) == .timedOut, "a layout before the shortcut is no lock")
        watch.lockRequested()
        watch.layoutArrived(lockScreen: false, offConsole: true)
        #expect(group.wait(timeout: .now()) == .success)
        let shown = watch.settle()
        #expect(shown)
    }

    @Test func atTheConsoleOnlyTheLockScreenFlagCounts() {
        let watch = LockScreenWatch()
        watch.lockRequested()
        watch.layoutArrived(lockScreen: false, offConsole: false)
        let shown = watch.settle()
        #expect(!shown)
    }
}
