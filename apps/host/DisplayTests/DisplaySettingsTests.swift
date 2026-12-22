import Foundation
import Testing

struct DisplaySettingsTests {
    private func settings(
        count: Int = 1,
        main: VirtualDisplaySpec = DisplaySettings.defaultMain,
        secondary: VirtualDisplaySpec = DisplaySettings.defaultSecondary
    ) -> DisplaySettings {
        DisplaySettings(displayCount: count, main: main, secondary: secondary)
    }

    @Test func defaultsAreValidAndUseOneDisplay() {
        let defaults = DisplaySettings.default
        #expect(defaults.isValid)
        #expect(defaults.activeDisplays == [DisplaySettings.defaultMain])
    }

    @Test func twoDisplaysUseMainThenSecondary() {
        let two = settings(count: 2)
        #expect(two.isValid)
        #expect(
            two.activeDisplays == [DisplaySettings.defaultMain, DisplaySettings.defaultSecondary])
    }

    @Test(arguments: [0, -1, 3])
    func rejectsUnsupportedDisplayCounts(count: Int) {
        #expect(settings(count: count).issues == [.unsupportedDisplayCount(count)])
    }

    @Test(arguments: [0, 3, -2])
    func rejectsUnsupportedScales(scale: Int) {
        let spec = VirtualDisplaySpec(widthPoints: 1470, heightPoints: 923, scale: scale)
        #expect(settings(main: spec).issues == [.unsupportedScale(.main)])
    }

    @Test func acceptsTheExactLimits() {
        let smallest = VirtualDisplaySpec(widthPoints: 800, heightPoints: 600, scale: 1)
        let largest = VirtualDisplaySpec(widthPoints: 3008, heightPoints: 1692, scale: 2)
        #expect(settings(count: 2, main: smallest, secondary: largest).isValid)
    }

    @Test func rejectsSizesJustOutsideTheLimits() {
        let tooSmall = VirtualDisplaySpec(widthPoints: 799, heightPoints: 600, scale: 2)
        let tooLarge = VirtualDisplaySpec(widthPoints: 3009, heightPoints: 1692, scale: 2)
        #expect(
            settings(count: 2, main: tooSmall, secondary: tooLarge).issues
                == [.tooSmall(.main), .tooLarge(.secondary)])
    }

    @Test func rejectsAHeightJustBelowTheMinimum() {
        let short = VirtualDisplaySpec(widthPoints: 800, heightPoints: 599, scale: 1)
        #expect(settings(main: short).issues == [.tooSmall(.main)])
    }

    @Test(arguments: [(1921, 1080), (1920, 1081)])
    func rejectsAnOddPixelSize(width: Int, height: Int) {
        let odd = VirtualDisplaySpec(widthPoints: width, heightPoints: height, scale: 1)
        #expect(settings(main: odd).issues == [.oddPixelSize(.main)])
    }

    @Test func rejectsHugeValuesWithoutOverflowing() {
        let huge = VirtualDisplaySpec(widthPoints: .max, heightPoints: .max, scale: 2)
        #expect(settings(main: huge).issues == [.tooLarge(.main)])
    }

    @Test func ignoresTheUnusedSecondaryDisplay() {
        let broken = VirtualDisplaySpec(widthPoints: 10, heightPoints: 10, scale: 7)
        #expect(settings(count: 1, secondary: broken).isValid)
    }

    @Test func roundTripsThroughAPropertyList() throws {
        let two = settings(count: 2)
        let data = try PropertyListEncoder().encode(two)
        #expect(try PropertyListDecoder().decode(DisplaySettings.self, from: data) == two)
    }

    @Test func readsTheDocumentedFileFormat() throws {
        let plist = """
            <?xml version="1.0" encoding="UTF-8"?>
            <plist version="1.0"><dict>
              <key>displayCount</key><integer>2</integer>
              <key>main</key><dict>
                <key>widthPoints</key><integer>1512</integer>
                <key>heightPoints</key><integer>982</integer>
                <key>scale</key><integer>2</integer>
              </dict>
              <key>secondary</key><dict>
                <key>widthPoints</key><integer>2560</integer>
                <key>heightPoints</key><integer>1440</integer>
                <key>scale</key><integer>1</integer>
              </dict>
            </dict></plist>
            """
        let decoded = try PropertyListDecoder().decode(DisplaySettings.self, from: Data(plist.utf8))
        #expect(
            decoded
                == settings(
                    count: 2,
                    main: VirtualDisplaySpec(widthPoints: 1512, heightPoints: 982, scale: 2),
                    secondary: VirtualDisplaySpec(widthPoints: 2560, heightPoints: 1440, scale: 1)))
    }

    @Test func fillsMissingKeysWithDefaults() throws {
        let plist = """
            <?xml version="1.0" encoding="UTF-8"?>
            <plist version="1.0"><dict><key>displayCount</key><integer>2</integer></dict></plist>
            """
        let decoded = try PropertyListDecoder().decode(DisplaySettings.self, from: Data(plist.utf8))
        #expect(decoded == settings(count: 2))
    }
}
