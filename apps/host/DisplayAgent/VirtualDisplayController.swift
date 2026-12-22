import CoreGraphics
import Foundation

final class VirtualDisplayController {
    private struct Entry {
        let token: UUID
        let spec: VirtualDisplaySpec
        let display: CueVirtualDisplay
    }

    private var entries: [Entry] = []
    private(set) var idsOfLastFailedCreation: Set<CGDirectDisplayID> = []
    var onTerminatedBySystem: () -> Void = {}

    var specs: [VirtualDisplaySpec] { entries.map(\.spec) }
    var mainID: CGDirectDisplayID? { entries.first?.display.displayID }
    var ids: Set<CGDirectDisplayID> { Set(entries.map(\.display.displayID)) }
    // CGDisplayIsActive is non-zero also for a display that never reached this session, as with
    // one created in a session in the background; only a display the session lists is there.
    func allActive(among online: Set<CGDirectDisplayID>) -> Bool {
        !entries.isEmpty
            && entries.allSatisfy {
                online.contains($0.display.displayID)
                    && CGDisplayIsActive($0.display.displayID) != 0
            }
    }

    // A change of the settings recreates every display, the main one included, so that the
    // displays and their identities always match the settings as a whole.
    func create(_ specs: [VirtualDisplaySpec]) -> Bool {
        release()
        idsOfLastFailedCreation = []
        for (role, spec) in zip([DisplayRole.main, .secondary], specs) {
            let identity = CueDisplayIdentity.identity(for: role)
            let token = UUID()
            guard
                let display = CueVirtualDisplay(
                    name: role == .main ? "Cue Display" : "Cue Display 2",
                    pointWidth: UInt32(spec.widthPoints), pointHeight: UInt32(spec.heightPoints),
                    scale: UInt32(spec.scale), vendorID: identity.vendor,
                    productID: identity.product, serialNumber: identity.serial,
                    onTermination: { [weak self] in self?.terminated(token) })
            else {
                Log.agent.error(
                    "Creating the \(role.rawValue, privacy: .public) virtual display failed")
                idsOfLastFailedCreation = ids
                release()
                return false
            }
            entries.append(Entry(token: token, spec: spec, display: display))
        }
        Log.agent.notice("Created \(self.entries.count) virtual display(s)")
        return true
    }

    // The displays are deallocated only after the list is empty, in case their termination
    // notification comes synchronously from the deallocation.
    func release() {
        guard !entries.isEmpty else { return }
        let released = entries
        entries = []
        withExtendedLifetime(released) {}
        Log.agent.notice("Released the virtual displays")
    }

    // A display that macOS ends by itself is forgotten; one the agent released is no longer
    // held, so its late notification is ignored.
    private func terminated(_ token: UUID) {
        guard entries.contains(where: { $0.token == token }) else { return }
        Log.agent.error("macOS ended a virtual display")
        onTerminatedBySystem()
    }

    // Each virtual display has the one mode of its settings, which macOS applies by itself a moment
    // after creating it, so only the arrangement is configured.
    func configureAsMain() -> CGError {
        var config: CGDisplayConfigRef?
        let begun = CGBeginDisplayConfiguration(&config)
        guard begun == .success, let config else { return begun }
        let specs = self.specs
        for (entry, origin) in zip(entries, VirtualLayout.origins(for: specs)) {
            let id = entry.display.displayID
            let placed = CGConfigureDisplayOrigin(config, id, Int32(origin.x), Int32(origin.y))
            Self.check(placed, "origin")
        }
        // Only the system's stand-in display can be online beside them here; it goes to the right.
        let own = ids
        var x = Int32(VirtualLayout.totalWidth(of: specs))
        for other in Self.activeDisplayIDs() where !own.contains(other) {
            Self.check(CGConfigureDisplayOrigin(config, other, x, 0), "origin")
            x += Int32(CGDisplayBounds(other).width)
        }
        return CGCompleteDisplayConfiguration(config, .forAppOnly)
    }

    // Before the virtual displays go, the monitor takes the origin, so that it is the main
    // display the moment they disappear. Other monitors move with it and keep their arrangement;
    // the virtual displays step aside to the right of them all.
    func makeMain(_ monitor: CGDirectDisplayID) -> CGError {
        var config: CGDisplayConfigRef?
        let begun = CGBeginDisplayConfiguration(&config)
        guard begun == .success, let config else { return begun }
        let own = ids
        let shift = CGDisplayBounds(monitor).origin
        Self.check(CGConfigureDisplayOrigin(config, monitor, 0, 0), "origin")
        var right = Int32(CGDisplayBounds(monitor).width)
        for display in Self.activeDisplayIDs() where !own.contains(display) && display != monitor {
            let bounds = CGDisplayBounds(display)
            let x = Int32(bounds.origin.x - shift.x)
            let y = Int32(bounds.origin.y - shift.y)
            Self.check(CGConfigureDisplayOrigin(config, display, x, y), "origin")
            right = max(right, x + Int32(bounds.width))
        }
        for id in own {
            Self.check(CGConfigureDisplayOrigin(config, id, right, 0), "origin")
            right += Int32(CGDisplayBounds(id).width)
        }
        return CGCompleteDisplayConfiguration(config, .forAppOnly)
    }

    private static func check(_ result: CGError, _ step: String) {
        if result != .success {
            Log.agent.error(
                "Configuring the \(step, privacy: .public) of a display failed: \(result.rawValue)")
        }
    }

    static func activeDisplayIDs() -> [CGDirectDisplayID] {
        var count: UInt32 = 0
        guard CGGetActiveDisplayList(0, nil, &count) == .success, count > 0 else { return [] }
        var ids = [CGDirectDisplayID](repeating: 0, count: Int(count))
        guard CGGetActiveDisplayList(count, &ids, &count) == .success else { return [] }
        return Array(ids.prefix(Int(count)))
    }
}
