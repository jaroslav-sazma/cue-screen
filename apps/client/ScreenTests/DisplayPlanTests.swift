import CoreGraphics
import Testing

struct DisplayPlanTests {
    private let main = RemoteDisplay(
        id: 1, isMain: true, points: CGRect(x: 0, y: 0, width: 1470, height: 923),
        framebuffer: CGRect(x: 0, y: 0, width: 2940, height: 1846))
    private let right = RemoteDisplay(
        id: 2, isMain: false, points: CGRect(x: 1470, y: 0, width: 1920, height: 1080),
        framebuffer: CGRect(x: 2940, y: 0, width: 1920, height: 1080))
    private let left = RemoteDisplay(
        id: 3, isMain: false, points: CGRect(x: -1280, y: 0, width: 1280, height: 800),
        framebuffer: CGRect(x: 0, y: 0, width: 1280, height: 800))
    private let macBook = LocalScreen(id: 10, size: CGSize(width: 1470, height: 923), isMain: true)
    private let monitor = LocalScreen(
        id: 20, size: CGSize(width: 1920, height: 1080), isMain: false)

    @Test func automaticallyOneMonitorShowsOneDisplayAndMoreShowTwo() {
        #expect(DisplayPlan.mode(localScreens: 1, choice: .automatic) == .single(.main))
        #expect(DisplayPlan.mode(localScreens: 2, choice: .automatic) == .both)
        #expect(DisplayPlan.mode(localScreens: 3, choice: .automatic) == .both)
        #expect(DisplayPlan.mode(localScreens: 2, choice: .main) == .single(.main))
        #expect(DisplayPlan.mode(localScreens: 1, choice: .second) == .single(.second))
    }

    @Test func aModeAsksTheMacForWhatItShows() {
        let displays = [right, main, left]
        #expect(DisplayPlan.request(.both, displays: displays) == .all)
        #expect(DisplayPlan.request(.single(.main), displays: displays) == .main)
        #expect(DisplayPlan.request(.single(.second), displays: displays) == .one(3))
        #expect(DisplayPlan.request(.single(.second), displays: [main]) == .main)
        #expect(DisplayPlan.request(.single(.second), displays: []) == .main)
    }

    @Test func theSecondDisplayIsTheLeftmostOther() {
        #expect(DisplayPlan.second(of: [right, main, left]) == left)
        #expect(DisplayPlan.second(of: [main]) == nil)
    }

    @Test func oneMonitorShowsOnlyTheMainDisplay() {
        #expect(DisplayPlan.shown([right, main], mode: .single(.main)) == [main])
        #expect(
            DisplayPlan.place([main], on: [monitor, macBook]) == [Placement(display: 1, screen: 10)]
        )
    }

    @Test func aSingleWindowShowsTheSecondDisplayOnceTheMacSendsIt() {
        let unsentMain = RemoteDisplay(
            id: 1, isMain: true, points: main.points, framebuffer: .zero)
        let unsentRight = RemoteDisplay(
            id: 2, isMain: false, points: right.points, framebuffer: .zero)
        let rightAlone = RemoteDisplay(
            id: 2, isMain: false, points: right.points,
            framebuffer: CGRect(x: 0, y: 0, width: 1920, height: 1080))
        #expect(DisplayPlan.shown([main, unsentRight], mode: .single(.second)) == [main])
        #expect(
            DisplayPlan.shown([unsentMain, rightAlone], mode: .single(.second)) == [rightAlone])
        #expect(DisplayPlan.shown([unsentMain, rightAlone], mode: .single(.main)) == [rightAlone])
        #expect(DisplayPlan.role(of: rightAlone, mode: .single(.second)) == .main)
        #expect(DisplayPlan.role(of: right, mode: .both) == .second)
    }

    @Test func twoMonitorsShowTheMainDisplayAndTheLeftmostOther() {
        #expect(DisplayPlan.shown([right, main, left], mode: .both) == [main, left])
        #expect(DisplayPlan.shown([main], mode: .both) == [main])
    }

    @Test func aDisplayTheMacDoesNotSendIsNotShown() {
        let unsent = RemoteDisplay(
            id: 1, isMain: true, points: main.points, framebuffer: .zero)
        #expect(DisplayPlan.shown([unsent, right], mode: .both) == [right])
        #expect(DisplayPlan.shown([], mode: .single(.main)).isEmpty)
    }

    @Test func connectingAndDisconnectingAMonitorSwitchesTheRequest() {
        let displays = [main, right]
        var screens = 1
        func request() -> DisplayRequest {
            DisplayPlan.request(
                DisplayPlan.mode(localScreens: screens, choice: .automatic), displays: displays)
        }
        #expect(request() == .main)
        screens = 2
        #expect(request() == .all)
        screens = 1
        #expect(request() == .main)
    }

    @Test func eachDisplayGoesToTheMonitorWhoseSizeSuitsIt() {
        let placements = DisplayPlan.place([main, right], on: [monitor, macBook])
        #expect(
            placements == [Placement(display: 1, screen: 10), Placement(display: 2, screen: 20)])
        let swapped = LocalScreen(id: 10, size: macBook.size, isMain: false)
        let mainMonitor = LocalScreen(id: 20, size: monitor.size, isMain: true)
        #expect(
            DisplayPlan.place([main, right], on: [mainMonitor, swapped])
                == [Placement(display: 1, screen: 10), Placement(display: 2, screen: 20)])
    }

    @Test func equalMonitorsPutTheMainDisplayOnTheMainMonitor() {
        let a = LocalScreen(id: 1, size: CGSize(width: 1920, height: 1080), isMain: false)
        let b = LocalScreen(id: 2, size: CGSize(width: 1920, height: 1080), isMain: true)
        let second = RemoteDisplay(
            id: 2, isMain: false, points: CGRect(x: 1470, y: 0, width: 1470, height: 923),
            framebuffer: right.framebuffer)
        #expect(
            DisplayPlan.place([main, second], on: [a, b])
                == [Placement(display: 1, screen: 2), Placement(display: 2, screen: 1)])
    }

    @Test func twoDisplaysOnOneMonitorShowTheFirst() {
        #expect(
            DisplayPlan.place([main, right], on: [macBook]) == [Placement(display: 1, screen: 10)])
        #expect(DisplayPlan.place([main], on: []).isEmpty)
    }
}
