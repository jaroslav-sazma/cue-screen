import CueCore
import Foundation

// The calls into the core that the input queue makes, with what a Mac that does not accept a
// message gets instead.
nonisolated enum CoreInput {
    static func keys(_ client: OpaquePointer, _ events: [KeyEvent]) -> CueResult {
        for event in events {
            let result = cue_client_key(client, event.keysym, event.down)
            guard result == .ok else { return result }
        }
        return .ok
    }

    // Without Apple's click message a press goes as a plain pointer event, and the Mac chains
    // clicks by its own double-click interval.
    static func click(
        _ client: OpaquePointer, _ point: FramebufferPoint, _ click: PointerClick
    ) -> CueResult {
        let result = cue_client_click(client, point.x, point.y, click.buttons, click.clicks)
        guard result == .unsupported else { return result }
        return cue_client_pointer(client, point.x, point.y, click.buttons)
    }

    static func scroll(_ client: OpaquePointer, _ step: ScrollStep) -> CueResult {
        let event = step.event
        let phase = gesturePhase(event.phase)
        if step.gesture {
            // Mask 0, as zDesk sends a gesture scroll and checked it with swiping between pages;
            // the 4 of a pinch and a rotation is what the Mac gives their version 1, which has
            // no mask.
            var gesture = CueGestureScroll(
                dx: Float(event.points[0]), dy: Float(event.points[1]), dz: 0, phase: phase,
                mask: 0, natural: event.flags & ScrollEvent.invertedFromDevice != 0,
                x: event.point.x, y: event.point.y)
            _ = cue_client_gesture_scroll(client, &gesture)
        }
        var scroll = CueScroll(
            lines: (event.lines[0], event.lines[1], event.lines[2]),
            fixed_lines: (event.fixedLines[0], event.fixedLines[1], event.fixedLines[2]),
            points: (event.points[0], event.points[1], event.points[2]), phase: phase,
            momentum: CueMomentumPhase(rawValue: event.momentum.rawValue) ?? .none,
            count: event.count, flags: event.flags, x: event.point.x, y: event.point.y)
        let result = cue_client_scroll(client, &scroll)
        guard result == .unsupported else { return result }
        for mask in WheelBits.masks(lines: event.lines[1], buttons: step.buttons) {
            let sent = cue_client_pointer(client, event.point.x, event.point.y, mask)
            guard sent == .ok else { return sent }
        }
        return .ok
    }

    static func series(_ client: OpaquePointer, begin: Bool, at point: FramebufferPoint)
        -> CueResult
    {
        cue_client_gesture_series(client, begin, CUE_GESTURE_SERIES_SCROLL, point.x, point.y)
    }

    static func gesturePhase(_ phase: GesturePhase) -> CueGesturePhase {
        CueGesturePhase(rawValue: phase.rawValue) ?? .none
    }

    // The names and the data go into one buffer, which is overwritten once the core has its copy.
    static func pasteboard(
        _ client: OpaquePointer, _ flavors: [PasteboardContents.Flavor], promises: Bool
    ) -> CueResult {
        var buffer: [UInt8] = []
        // Grown once, so that no copy of the data is freed before it is overwritten.
        buffer.reserveCapacity(flavors.reduce(0) { $0 + $1.name.utf8.count + $1.data.count })
        var ranges: [(name: Range<Int>, data: Range<Int>)] = []
        for flavor in flavors {
            let name = buffer.count..<buffer.count + flavor.name.utf8.count
            buffer += flavor.name.utf8
            let data = buffer.count..<buffer.count + flavor.data.count
            buffer += flavor.data
            ranges.append((name, data))
        }
        defer { buffer.withUnsafeMutableBufferPointer { $0.update(repeating: 0) } }
        return buffer.withUnsafeBufferPointer { bytes in
            func slice(_ range: Range<Int>) -> CueBytes {
                CueBytes(
                    data: range.isEmpty ? nil : bytes.baseAddress.map { $0 + range.lowerBound },
                    len: range.count)
            }
            let cueFlavors = ranges.map { CueFlavor(name: slice($0.name), data: slice($0.data)) }
            return cueFlavors.withUnsafeBufferPointer { cueFlavors in
                var item = CuePasteboardItem(
                    flavors: cueFlavors.baseAddress, flavor_count: cueFlavors.count)
                return cue_client_pasteboard_send(client, &item, 1, promises)
            }
        }
    }
}
