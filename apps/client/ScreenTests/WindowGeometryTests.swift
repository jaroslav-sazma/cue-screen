import CoreGraphics
import Testing

struct WindowGeometryTests {
    @Test func aWindowTakesTheDisplaysSizeInPointsWhenItFits() {
        let size = WindowGeometry.contentSize(
            points: CGSize(width: 1470, height: 923), available: CGSize(width: 1920, height: 1050))
        #expect(size == CGSize(width: 1470, height: 923))
        let exactly = WindowGeometry.contentSize(
            points: CGSize(width: 1470, height: 895), available: CGSize(width: 1470, height: 895))
        #expect(exactly == CGSize(width: 1470, height: 895), "pixel for pixel, not shrunk")
    }

    @Test func aLargerDisplayShrinksToFitBelowTheTitleBarKeepingItsShape() {
        let size = WindowGeometry.contentSize(
            points: CGSize(width: 1920, height: 1080), available: CGSize(width: 1470, height: 900))
        #expect(size == CGSize(width: 1470, height: 826))
        let underTitleBar = WindowGeometry.contentSize(
            points: CGSize(width: 1470, height: 923), available: CGSize(width: 1470, height: 895))
        #expect(underTitleBar == CGSize(width: 1425, height: 895))
    }

    @Test func aWindowStaysWithinTheVisibleFrame() {
        let visible = CGRect(x: 0, y: 70, width: 1470, height: 853)
        #expect(
            WindowGeometry.centred(CGSize(width: 1000, height: 600), in: visible)
                == CGPoint(x: 235, y: 196))
        #expect(
            WindowGeometry.clamped(
                CGRect(x: 900, y: 500, width: 1000, height: 600), in: visible)
                == CGPoint(x: 470, y: 323))
        #expect(
            WindowGeometry.clamped(
                CGRect(x: -50, y: 0, width: 1000, height: 600), in: visible)
                == CGPoint(x: 0, y: 70))
        #expect(
            WindowGeometry.clamped(
                CGRect(x: 0, y: 0, width: 1600, height: 900), in: visible)
                == CGPoint(x: 0, y: 23),
            "a frame too large keeps its title bar on the screen")
    }

    @Test func thePictureFillsWhatFitsWithoutDistortion() {
        let exact = WindowGeometry.viewport(
            source: CGSize(width: 2940, height: 1846), drawable: CGSize(width: 2940, height: 1846))
        #expect(exact == CGRect(x: 0, y: 0, width: 2940, height: 1846))
        let taller = WindowGeometry.viewport(
            source: CGSize(width: 2940, height: 1846), drawable: CGSize(width: 2940, height: 1912))
        #expect(taller == CGRect(x: 0, y: 33, width: 2940, height: 1846))
        let wide = WindowGeometry.viewport(
            source: CGSize(width: 1000, height: 500), drawable: CGSize(width: 3000, height: 1000))
        #expect(wide == CGRect(x: 500, y: 0, width: 2000, height: 1000))
    }

    @Test func inFullScreenThePictureStaysBelowTheCameraHousing() {
        // A MacBook Air 13": 1470 × 956 points, the top 33 of them beside the camera housing.
        let screen = CGRect(x: 0, y: 0, width: 1470, height: 956)
        let safeArea = CGRect(x: 0, y: 0, width: 1470, height: 923)
        let below = WindowGeometry.insets(
            of: CGRect(x: 0, y: 0, width: 1470, height: 923), on: screen, outside: safeArea,
            scale: 2)
        #expect(below == .zero, "macOS placed the window below the camera housing already")
        let whole = WindowGeometry.viewport(
            source: CGSize(width: 2940, height: 1846), drawable: CGSize(width: 2940, height: 1846),
            insets: below)
        #expect(whole == CGRect(x: 0, y: 0, width: 2940, height: 1846), "pixel for pixel")

        let notch = WindowGeometry.insets(of: screen, on: screen, outside: safeArea, scale: 2)
        #expect(notch == PixelInsets(top: 66))
        let fits = WindowGeometry.viewport(
            source: CGSize(width: 2940, height: 1846), drawable: CGSize(width: 2940, height: 1912),
            insets: notch)
        #expect(
            fits == CGRect(x: 0, y: 66, width: 2940, height: 1846),
            "the size of the safe area, so pixel for pixel")
        let beside = WindowGeometry.insets(
            of: CGRect(x: 1470, y: 0, width: 1920, height: 1080),
            on: CGRect(x: 1470, y: 0, width: 1920, height: 1080),
            outside: CGRect(x: 1470, y: 0, width: 1920, height: 1080), scale: 1)
        #expect(beside == .zero, "a screen without a camera housing")
        let across = WindowGeometry.insets(
            of: CGRect(x: 1000, y: -200, width: 1000, height: 800), on: screen,
            outside: safeArea, scale: 2)
        #expect(across == .zero, "a window partly beyond its screen, as across two monitors")
        let larger = WindowGeometry.viewport(
            source: CGSize(width: 3840, height: 2160), drawable: CGSize(width: 2940, height: 1912),
            insets: notch)
        #expect(larger == CGRect(x: 0, y: 162, width: 2940, height: 1654))
        let fractional = WindowGeometry.viewport(
            source: CGSize(width: 100, height: 100), drawable: CGSize(width: 100, height: 200),
            insets: PixelInsets(top: 65.5))
        #expect(fractional.minY >= 65.5 && fractional.maxY <= 200)
    }

    @Test func aRememberedFrameReturnsWhereAMonitorStillShowsIt() {
        let laptop = CGRect(x: 0, y: 0, width: 1470, height: 919)
        let monitor = CGRect(x: 1470, y: 0, width: 1920, height: 1055)
        let onMonitor = CGRect(x: 1500, y: 20, width: 1000, height: 700)
        #expect(WindowGeometry.restored(onMonitor, visibleFrames: [laptop, monitor]) == onMonitor)
        #expect(WindowGeometry.restored(onMonitor, visibleFrames: [laptop]) == nil)
        let straddling = CGRect(x: 1000, y: 100, width: 800, height: 600)
        #expect(
            WindowGeometry.restored(straddling, visibleFrames: [laptop, monitor])
                == CGRect(x: 670, y: 100, width: 800, height: 600))
        let tooLarge = CGRect(x: 0, y: 0, width: 1600, height: 900)
        #expect(WindowGeometry.restored(tooLarge, visibleFrames: [laptop]) == nil)
        #expect(WindowGeometry.restored(.zero, visibleFrames: [laptop]) == nil)
    }
}
