import CoreGraphics
import Testing

struct PointerMappingTests {
    private func map(
        _ location: CGPoint, view: CGSize, drawable: CGSize, insets: PixelInsets = .zero,
        source: CGRect
    ) -> FramebufferPoint? {
        PointerMapping.framebufferPoint(
            location, viewSize: view, drawableSize: drawable, insets: insets, source: source)
    }

    @Test func aPictureShownPixelForPixelMapsEachPointToItsPixels() {
        let view = CGSize(width: 1470, height: 923)
        let drawable = CGSize(width: 2940, height: 1846)
        let source = CGRect(x: 0, y: 0, width: 2940, height: 1846)
        #expect(
            map(CGPoint(x: 0, y: 923), view: view, drawable: drawable, source: source)
                == FramebufferPoint(x: 0, y: 0), "AppKit's top left is the framebuffer's origin")
        #expect(
            map(CGPoint(x: 100.5, y: 900), view: view, drawable: drawable, source: source)
                == FramebufferPoint(x: 201, y: 46))
        #expect(
            map(CGPoint(x: 1470, y: 0), view: view, drawable: drawable, source: source)
                == FramebufferPoint(x: 2939, y: 1845), "the far edge is the last pixel")
    }

    @Test func aDisplayOfTheCombinedFramebufferIsOffsetByItsRectangle() {
        let source = CGRect(x: 2940, y: 0, width: 1920, height: 1080)
        let point = map(
            CGPoint(x: 0, y: 540), view: CGSize(width: 960, height: 540),
            drawable: CGSize(width: 1920, height: 1080), source: source)
        #expect(point == FramebufferPoint(x: 2940, y: 0))
        let middle = map(
            CGPoint(x: 480, y: 270), view: CGSize(width: 960, height: 540),
            drawable: CGSize(width: 1920, height: 1080), source: source)
        #expect(middle == FramebufferPoint(x: 3900, y: 540))
    }

    @Test func aScaledPictureMapsThroughItsScale() {
        // A 2940×1846 display in a window of 735×461.5 points at 2×: half size.
        let source = CGRect(x: 0, y: 0, width: 2940, height: 1846)
        let point = map(
            CGPoint(x: 367.5, y: 461.5 - 100), view: CGSize(width: 735, height: 461.5),
            drawable: CGSize(width: 1470, height: 923), source: source)
        #expect(point == FramebufferPoint(x: 1470, y: 400))
    }

    @Test func blackBarsAndTheCameraHousingAreLeftOut() {
        // Full screen on a 1512×982 MacBook: 64 pixels of housing at the top, the picture of a
        // 2940×1836 display letterboxed below it.
        let view = CGSize(width: 1512, height: 982)
        let drawable = CGSize(width: 3024, height: 1964)
        let insets = PixelInsets(top: 64)
        let source = CGRect(x: 0, y: 0, width: 2940, height: 1836)
        let viewport = WindowGeometry.viewport(
            source: source.size, drawable: drawable, insets: insets)
        let topLeft = CGPoint(x: viewport.minX / 2, y: 982 - viewport.minY / 2)
        #expect(
            map(topLeft, view: view, drawable: drawable, insets: insets, source: source)
                == FramebufferPoint(x: 0, y: 0))
        #expect(
            map(
                CGPoint(x: 0, y: 982), view: view, drawable: drawable, insets: insets,
                source: source)
                == FramebufferPoint(x: 0, y: 0), "the housing's row goes to the top row")
    }

    @Test func aDragPastTheWindowIsClampedToTheDisplay() {
        let source = CGRect(x: 2940, y: 100, width: 1920, height: 1080)
        let view = CGSize(width: 960, height: 540)
        let drawable = CGSize(width: 1920, height: 1080)
        #expect(
            map(CGPoint(x: -300, y: 900), view: view, drawable: drawable, source: source)
                == FramebufferPoint(x: 2940, y: 100))
        #expect(
            map(CGPoint(x: 5000, y: -5000), view: view, drawable: drawable, source: source)
                == FramebufferPoint(x: 4859, y: 1179))
        #expect(
            map(CGPoint(x: CGFloat.nan, y: 0), view: view, drawable: drawable, source: source)
                == FramebufferPoint(x: 2940, y: 1179))
    }

    @Test func nothingMapsBeforeThereIsAPictureOrADrawable() {
        let source = CGRect(x: 0, y: 0, width: 100, height: 100)
        #expect(
            map(.zero, view: .zero, drawable: CGSize(width: 10, height: 10), source: source) == nil)
        #expect(
            map(.zero, view: CGSize(width: 10, height: 10), drawable: .zero, source: source) == nil)
        #expect(
            map(
                .zero, view: CGSize(width: 10, height: 10), drawable: CGSize(width: 10, height: 10),
                source: .zero) == nil)
    }
}

struct PointerButtonsTests {
    @Test func theMaskUsesCGMouseButtonBits() {
        #expect(PointerButton(buttonNumber: 0) == .left)
        #expect(PointerButton(buttonNumber: 1) == .right)
        #expect(PointerButton(buttonNumber: 2) == .middle)
        #expect(PointerButton(buttonNumber: 3) == nil)
        #expect(PointerButton.right.rawValue == 0x02 && PointerButton.middle.rawValue == 0x04)
    }

    @Test func aReleaseRepeatsItsPressesCount() {
        var buttons = PointerButtons()
        let double = buttons.press(.left, clickCount: 2)
        #expect(double == PointerClick(buttons: 0x01, clicks: 2))
        let right = buttons.press(.right, clickCount: 1)
        #expect(right == PointerClick(buttons: 0x03, clicks: 1))
        let leftUp = buttons.release(.left)
        #expect(leftUp == PointerClick(buttons: 0x02, clicks: 2))
        let again = buttons.release(.left)
        #expect(again == nil, "no release without a press")
        #expect(buttons.mask == 0x02)
    }

    @Test func theCountStaysWithinWhatTheMessageCarries() {
        var buttons = PointerButtons()
        let many = buttons.press(.left, clickCount: 9)
        #expect(many.clicks == 7)
        let none = buttons.press(.middle, clickCount: 0)
        #expect(none.clicks == 1)
        let released = buttons.releaseAll()
        #expect(
            released == [
                PointerClick(buttons: 0x04, clicks: 7), PointerClick(buttons: 0, clicks: 1),
            ])
        #expect(buttons.mask == 0)
        let twice = buttons.releaseAll()
        #expect(twice.isEmpty)
    }
}

struct ActivationClicksTests {
    @Test func theClickThatActivatedTheAppStaysLocalWithItsRelease() {
        var clicks = ActivationClicks()
        clicks.appWillBecomeActive(at: 100)
        let press = clicks.dropsPress(.left, at: 99.98, appActive: true)
        #expect(press, "pressed before the app became active")
        let release = clicks.dropsRelease(.left)
        #expect(release)
        let next = clicks.dropsPress(.left, at: 100.4, appActive: true)
        #expect(!next)
        let nextRelease = clicks.dropsRelease(.left)
        #expect(!nextRelease)
    }

    @Test func onlyTheFirstPressAfterTheActivationIsWeighed() {
        var clicks = ActivationClicks()
        clicks.appWillBecomeActive(at: 100)
        let later = clicks.dropsPress(.right, at: 105, appActive: true)
        #expect(!later, "activated another way, as with Command-Tab, and clicked after")
        let stale = clicks.dropsPress(.left, at: 99, appActive: true)
        #expect(!stale, "the activation was used up")
    }

    @Test func aPressWhileTheAppIsInactiveStaysLocal() {
        var clicks = ActivationClicks()
        let press = clicks.dropsPress(.middle, at: 50, appActive: false)
        #expect(press, "a Command-click into a window of an inactive app")
        let other = clicks.dropsRelease(.left)
        #expect(!other)
        let release = clicks.dropsRelease(.middle)
        #expect(release)
    }

    @Test func aClickBetweenWindowsOfTheActiveAppGoesToTheMac() {
        var clicks = ActivationClicks()
        let press = clicks.dropsPress(.left, at: 10, appActive: true)
        #expect(!press)
    }
}
