import Foundation
import Testing

struct SettingsLoaderTests {
    @Test func usesTheDefaultsWithoutAFile() {
        let result = SettingsLoader.interpret(nil, fileExists: false)
        #expect(result.settings == .default)
        #expect(result.outcome == .missing)
    }

    @Test func reportsAFileThatCannotBeRead() {
        let result = SettingsLoader.interpret(nil, fileExists: true)
        #expect(result.settings == .default)
        #expect(result.outcome == .unreadable)
    }

    @Test func usesTheDefaultsForAnUnreadableFile() {
        let result = SettingsLoader.interpret(Data("not a property list".utf8), fileExists: true)
        #expect(result.settings == .default)
        #expect(result.outcome == .unreadable)
    }

    @Test func usesTheDefaultsForInvalidSettings() throws {
        let invalid = DisplaySettings(
            displayCount: 2, main: DisplaySettings.defaultMain,
            secondary: VirtualDisplaySpec(widthPoints: 100, heightPoints: 100, scale: 1))
        let result = SettingsLoader.interpret(
            try PropertyListEncoder().encode(invalid), fileExists: true)
        #expect(result.settings == .default)
        #expect(result.outcome == .invalid([.tooSmall(.secondary)]))
    }

    @Test func loadsValidSettings() throws {
        let valid = DisplaySettings(
            displayCount: 2, main: DisplaySettings.defaultMain,
            secondary: DisplaySettings.defaultSecondary)
        let result = SettingsLoader.interpret(
            try PropertyListEncoder().encode(valid), fileExists: true)
        #expect(result.settings == valid)
        #expect(result.outcome == .loaded)
    }
}
