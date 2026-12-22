nonisolated enum DisplayRole: String, Codable, Sendable {
    case main
    case secondary
}

nonisolated struct VirtualDisplaySpec: Codable, Equatable, Sendable {
    var widthPoints: Int
    var heightPoints: Int
    var scale: Int
}

nonisolated enum DisplaySettingsIssue: Equatable, Sendable {
    case unsupportedDisplayCount(Int)
    case unsupportedScale(DisplayRole)
    case tooSmall(DisplayRole)
    case tooLarge(DisplayRole)
    case oddPixelSize(DisplayRole)
}

nonisolated struct DisplaySettings: Equatable, Sendable {
    struct Size: Equatable, Sendable {
        let width: Int
        let height: Int
    }

    static let minimumPoints = Size(width: 800, height: 600)
    static let maximumPixels = Size(width: 6016, height: 3384)
    static let supportedScales: Set<Int> = [1, 2]
    static let supportedDisplayCounts: ClosedRange<Int> = 1...2

    static let defaultMain = VirtualDisplaySpec(widthPoints: 1470, heightPoints: 923, scale: 2)
    static let defaultSecondary = VirtualDisplaySpec(
        widthPoints: 1920, heightPoints: 1080, scale: 1)
    static let `default` = DisplaySettings(
        displayCount: 1, main: defaultMain, secondary: defaultSecondary)

    var displayCount: Int
    var main: VirtualDisplaySpec
    // Kept while only one display is used, so that switching back to two restores its size.
    var secondary: VirtualDisplaySpec

    var activeDisplays: [VirtualDisplaySpec] {
        displayCount >= 2 ? [main, secondary] : [main]
    }

    var issues: [DisplaySettingsIssue] {
        var found: [DisplaySettingsIssue] = []
        if !Self.supportedDisplayCounts.contains(displayCount) {
            found.append(.unsupportedDisplayCount(displayCount))
        }
        let checked: [(DisplayRole, VirtualDisplaySpec)] =
            displayCount >= 2 ? [(.main, main), (.secondary, secondary)] : [(.main, main)]
        for (role, spec) in checked {
            found += Self.issues(of: spec, as: role)
        }
        return found
    }

    var isValid: Bool { issues.isEmpty }

    // Sizes are compared in points against the pixel limit divided by the scale, so that a
    // hostile settings file cannot overflow the multiplication.
    private static func issues(of spec: VirtualDisplaySpec, as role: DisplayRole)
        -> [DisplaySettingsIssue]
    {
        guard supportedScales.contains(spec.scale) else { return [.unsupportedScale(role)] }
        if spec.widthPoints < minimumPoints.width || spec.heightPoints < minimumPoints.height {
            return [.tooSmall(role)]
        }
        if spec.widthPoints > maximumPixels.width / spec.scale
            || spec.heightPoints > maximumPixels.height / spec.scale
        {
            return [.tooLarge(role)]
        }
        if (spec.widthPoints * spec.scale) % 2 != 0 || (spec.heightPoints * spec.scale) % 2 != 0 {
            return [.oddPixelSize(role)]
        }
        return []
    }
}

// The key names are the contract with the settings file on disk. A missing top-level key falls
// back to its default, so a file written by an older version still loads; a file that cannot be
// decoded at all gives way to the defaults where it is loaded.
nonisolated extension DisplaySettings: Codable {
    private enum CodingKeys: String, CodingKey {
        case displayCount
        case main
        case secondary
    }

    init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        displayCount =
            try container.decodeIfPresent(Int.self, forKey: .displayCount)
            ?? Self.default.displayCount
        main =
            try container.decodeIfPresent(VirtualDisplaySpec.self, forKey: .main)
            ?? Self.defaultMain
        secondary =
            try container.decodeIfPresent(VirtualDisplaySpec.self, forKey: .secondary)
            ?? Self.defaultSecondary
    }
}
