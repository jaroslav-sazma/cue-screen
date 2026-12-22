import CoreGraphics

nonisolated struct RemoteDisplay: Equatable, Sendable {
    let id: UInt32
    let isMain: Bool
    // In the Mac's arrangement of its displays.
    let points: CGRect
    // Where it lies in the framebuffer; empty when the Mac does not send it.
    let framebuffer: CGRect
}

nonisolated struct LocalScreen: Equatable, Sendable {
    let id: Int
    // The area a window may take, in points.
    let size: CGSize
    let isMain: Bool
}

nonisolated enum DisplayRequest: Equatable, Sendable {
    // The Mac sends only its main display, and spends nothing on the others.
    case main
    // The Mac sends all its displays in one framebuffer, which the windows share.
    case all
    // The Mac sends this display alone.
    case one(UInt32)
}

// How many windows a session shows: the main display and a second one, each on a monitor of its
// own, or one display alone.
nonisolated enum DisplayMode: Equatable, Sendable {
    case both
    case single(WindowRole)
}

nonisolated struct Placement: Equatable, Sendable {
    let display: UInt32
    let screen: Int
}

// Which of the Mac's displays the local monitors show. Automatically, one local monitor shows the
// main display only, which the user may switch for the second; two or more show the main display
// and one other, each on a monitor of its own, the one whose size suits it best. The second
// display is the leftmost of the others.
nonisolated enum DisplayPlan {
    static func mode(localScreens: Int, choice: DisplayChoice) -> DisplayMode {
        switch choice {
        case .automatic: localScreens >= 2 ? .both : .single(.main)
        case .main: .single(.main)
        case .second: .single(.second)
        }
    }

    // A second display the Mac lacks is asked for as its main one.
    static func request(_ mode: DisplayMode, displays: [RemoteDisplay]) -> DisplayRequest {
        switch mode {
        case .both: .all
        case .single(.main): .main
        case .single(.second): second(of: displays).map { .one($0.id) } ?? .main
        }
    }

    static func second(of displays: [RemoteDisplay]) -> RemoteDisplay? {
        let main = displays.first(where: \.isMain) ?? displays.first
        return displays.filter { $0.id != main?.id }
            .min { ($0.points.minX, $0.points.minY) < ($1.points.minX, $1.points.minY) }
    }

    // What the windows show of what the Mac sends: until it follows a new request, a single
    // window shows whichever display it still sends.
    static func shown(_ displays: [RemoteDisplay], mode: DisplayMode) -> [RemoteDisplay] {
        let sent = displays.filter { !$0.framebuffer.isEmpty }
        guard let main = sent.first(where: \.isMain) ?? sent.first else { return [] }
        switch mode {
        case .both:
            return [main] + (second(of: sent).map { [$0] } ?? [])
        case .single(.main):
            return [main]
        case .single(.second):
            return [second(of: sent) ?? main]
        }
    }

    // The window a display goes to: in single mode always the one window, which keeps its place
    // when the user switches displays.
    static func role(of display: RemoteDisplay, mode: DisplayMode) -> WindowRole {
        mode == .both && !display.isMain ? .second : .main
    }

    static func place(_ shown: [RemoteDisplay], on screens: [LocalScreen]) -> [Placement] {
        guard let mainScreen = screens.first(where: \.isMain) ?? screens.first else { return [] }
        guard shown.count >= 2, screens.count >= 2 else {
            return shown.prefix(1).map { Placement(display: $0.id, screen: mainScreen.id) }
        }
        let pair = Array(shown.prefix(2))
        var best: (cost: Double, placements: [Placement])?
        for first in screens {
            for second in screens where second.id != first.id {
                let cost =
                    mismatch(pair[0].points.size, first.size)
                    + mismatch(pair[1].points.size, second.size)
                let mainOnMain = pair[0].isMain && first.id == mainScreen.id
                let placements = [
                    Placement(display: pair[0].id, screen: first.id),
                    Placement(display: pair[1].id, screen: second.id),
                ]
                let better =
                    best.map {
                        cost < $0.cost - 1e-9 || (abs(cost - $0.cost) <= 1e-9 && mainOnMain)
                    } ?? true
                if better {
                    best = (cost, placements)
                }
            }
        }
        return best?.placements ?? []
    }

    // How far apart two sizes are, as a ratio in each direction.
    private static func mismatch(_ display: CGSize, _ screen: CGSize) -> Double {
        guard display.width > 0, display.height > 0, screen.width > 0, screen.height > 0 else {
            return .infinity
        }
        return abs(log(display.width / screen.width)) + abs(log(display.height / screen.height))
    }
}
