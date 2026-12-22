import CoreGraphics

// Insets from the edges of a drawable, in its pixels, top first as Metal counts.
nonisolated struct PixelInsets: Equatable, Sendable {
    var top: CGFloat = 0
    var left: CGFloat = 0
    var bottom: CGFloat = 0
    var right: CGFloat = 0

    static let zero = PixelInsets()
}

nonisolated enum WindowGeometry {
    // The window's content size for a remote display: its own size in points, shrunk to fit
    // `available`, the content area the screen leaves below a title bar, when it is larger. On a
    // local screen of the remote display's density the picture then lands pixel for pixel.
    static func contentSize(points: CGSize, available: CGSize) -> CGSize {
        guard points.width > 0, points.height > 0 else { return available }
        let fit = min(1, available.width / points.width, available.height / points.height)
        guard fit < 1 else { return points }
        return CGSize(
            width: (points.width * fit).rounded(.down),
            height: (points.height * fit).rounded(.down))
    }

    // Where a window frame of `size` goes, centred in the visible frame of its screen.
    static func centred(_ size: CGSize, in visible: CGRect) -> CGPoint {
        clamped(
            CGRect(
                x: (visible.midX - size.width / 2).rounded(.down),
                y: (visible.midY - size.height / 2).rounded(.down),
                width: size.width, height: size.height),
            in: visible)
    }

    // A remembered window frame, if a monitor still shows at least half of it: kept within that
    // monitor's visible frame, or nil when it no longer fits there.
    static func restored(_ saved: CGRect, visibleFrames: [CGRect]) -> CGRect? {
        let area = saved.width * saved.height
        guard area > 0 else { return nil }
        let best = visibleFrames.max {
            overlap($0, saved) < overlap($1, saved)
        }
        guard let visible = best, overlap(visible, saved) * 2 >= area,
            saved.width <= visible.width, saved.height <= visible.height
        else { return nil }
        return CGRect(origin: clamped(saved, in: visible), size: saved.size)
    }

    private static func overlap(_ a: CGRect, _ b: CGRect) -> CGFloat {
        let shared = a.intersection(b)
        return shared.isNull ? 0 : shared.width * shared.height
    }

    // The origin that keeps `frame` within the visible frame; one too large keeps its top left
    // corner, and so its title bar, on the screen. AppKit's coordinates grow upwards.
    static func clamped(_ frame: CGRect, in visible: CGRect) -> CGPoint {
        CGPoint(
            x: max(visible.minX, min(frame.minX, visible.maxX - frame.width)),
            y: min(visible.maxY - frame.height, max(frame.minY, visible.minY)))
    }

    // The part of a view on its screen but outside the screen's safe area, all in screen
    // points, as insets of its drawable; what lies beyond the screen, as of a window dragged
    // partly off it or across two monitors, is no inset. A window in full screen usually ends
    // below the camera housing already.
    static func insets(
        of view: CGRect, on screen: CGRect, outside safeArea: CGRect, scale: CGFloat
    ) -> PixelInsets {
        let shown = view.intersection(screen)
        guard !view.isEmpty, !shown.isNull, !shown.isEmpty else { return .zero }
        func edge(_ points: CGFloat, within extent: CGFloat) -> CGFloat {
            min(max(0, points), extent) * scale
        }
        return PixelInsets(
            top: edge(shown.maxY - safeArea.maxY, within: view.height),
            left: edge(safeArea.minX - shown.minX, within: view.width),
            bottom: edge(safeArea.minY - shown.minY, within: view.height),
            right: edge(shown.maxX - safeArea.maxX, within: view.width))
    }

    // Where the picture goes in a drawable: as large as fits within the insets without
    // distortion, centred, on whole pixels; black bars fill the rest, the camera housing
    // included. Of the same size as the source, it is drawn pixel for pixel.
    static func viewport(
        source: CGSize, drawable: CGSize, insets: PixelInsets = .zero
    ) -> CGRect {
        let area = CGRect(
            x: insets.left.rounded(.up), y: insets.top.rounded(.up),
            width: drawable.width - insets.left.rounded(.up) - insets.right.rounded(.up),
            height: drawable.height - insets.top.rounded(.up) - insets.bottom.rounded(.up))
        guard source.width > 0, source.height > 0, area.width > 0, area.height > 0 else {
            return CGRect(origin: .zero, size: drawable)
        }
        let scale = min(area.width / source.width, area.height / source.height)
        let size = CGSize(
            width: (source.width * scale).rounded(), height: (source.height * scale).rounded())
        return CGRect(
            x: area.minX + ((area.width - size.width) / 2).rounded(.down),
            y: area.minY + ((area.height - size.height) / 2).rounded(.down),
            width: size.width, height: size.height)
    }
}
