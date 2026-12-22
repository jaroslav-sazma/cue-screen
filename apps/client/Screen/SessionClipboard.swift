import AppKit
import CueCore
import Synchronization

// This Mac's pasteboard as the sessions share it: which session put its current contents there,
// so that none is offered back to the Mac it came from.
final class ClipboardHub {
    static let enabledKey = "SharesClipboard"

    private var written: (changeCount: Int, session: UUID, offer: PasteboardOffer)?

    static var isEnabled: Bool {
        UserDefaults.standard.bool(forKey: enabledKey)
    }

    func wroteCurrent(_ changeCount: Int, session: UUID) -> Bool {
        written?.changeCount == changeCount && written?.session == session
    }

    // The flavours are declared now and their data fetched from the Mac only when an app here
    // pastes. It is not handed on to other devices through Universal Clipboard, though another
    // session may offer it to its own Mac.
    func offer(
        _ types: [String], from session: UUID, fetch: @escaping @Sendable () -> [String: Data]
    ) {
        let pasteboard = NSPasteboard.general
        pasteboard.prepareForNewContents(with: .currentHostOnly)
        let offer = PasteboardOffer(fetch: fetch)
        let item = NSPasteboardItem()
        item.setDataProvider(offer, forTypes: types.map { NSPasteboard.PasteboardType($0) })
        guard pasteboard.writeObjects([item]) else {
            Log.clipboard.error("The Mac's clipboard could not be put on this Mac's.")
            return
        }
        written = (pasteboard.changeCount, session, offer)
    }

    // Data a session offered and nothing fetched cannot come any more once it ends, or once the
    // clipboard is no longer shared.
    func withdraw(_ session: UUID) {
        guard let written, written.session == session else { return }
        self.written = nil
        if NSPasteboard.general.changeCount == written.changeCount, !written.offer.fetched {
            NSPasteboard.general.clearContents()
        }
    }
}

// The provider of an offer. AppKit may ask on any thread; the first request that gets the data
// fetches it for every flavour, which later ones take, until the pasteboard lets the offer go. A
// fetch that brought nothing is tried again by the next request.
nonisolated final class PasteboardOffer: NSObject, NSPasteboardItemDataProvider, Sendable {
    private struct State {
        var fetch: (@Sendable () -> [String: Data])?
        var data: [String: Data]?
    }

    private let state: Mutex<State>
    // Apart from the state, which a fetch holds while it waits for the Mac.
    private let hasData = Atomic(false)

    init(fetch: @escaping @Sendable () -> [String: Data]) {
        state = Mutex(State(fetch: fetch))
    }

    var fetched: Bool {
        hasData.load(ordering: .acquiring)
    }

    func pasteboard(
        _ pasteboard: NSPasteboard?, item: NSPasteboardItem,
        provideDataForType type: NSPasteboard.PasteboardType
    ) {
        let data = state.withLock { state -> Data? in
            if state.data == nil, let fetched = state.fetch?(), !fetched.isEmpty {
                state.data = fetched
                state.fetch = nil
                hasData.store(true, ordering: .releasing)
            }
            return state.data?[type.rawValue]
        }
        if let data {
            item.setData(data, forType: type)
        }
    }

    func pasteboardFinishedWithDataProvider(_ pasteboard: NSPasteboard) {
        state.withLock { state in
            state.data = nil
            state.fetch = nil
        }
    }
}

// The clipboard of one session: ClipboardSync decides, this carries it out.
final class SessionClipboard {
    private let id: UUID
    private let session: CoreSession
    private let hub: ClipboardHub
    private var sync: ClipboardSync
    private var observer: NSObjectProtocol?

    // `enabled` is what the core was told when the session was made.
    init(id: UUID, session: CoreSession, hub: ClipboardHub, enabled: Bool) {
        self.id = id
        self.session = session
        self.hub = hub
        sync = ClipboardSync(
            token: UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased(),
            enabled: enabled)
        observer = NotificationCenter.default.addObserver(
            forName: UserDefaults.didChangeNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.settingChanged() }
        }
    }

    func close() {
        if let observer {
            NotificationCenter.default.removeObserver(observer)
        }
        observer = nil
        hub.withdraw(id)
    }

    private func settingChanged() {
        let enabled = ClipboardHub.isEnabled
        guard enabled != sync.enabled else { return }
        sync.setEnabled(enabled)
        session.watchPasteboard(enabled)
        if !enabled {
            hub.withdraw(id)
        }
    }

    // Reading the types of the pasteboard's first item does not count as pasting for macOS's
    // pasteboard privacy; reading data does.
    func windowBecameKey() {
        let pasteboard = NSPasteboard.general
        let changeCount = pasteboard.changeCount
        let types = pasteboard.pasteboardItems?.first?.types.map(\.rawValue) ?? []
        perform(
            sync.localPasteboard(
                changeCount: changeCount, types: types,
                writtenHere: hub.wroteCurrent(changeCount, session: id),
                now: ProcessInfo.processInfo.systemUptime))
    }

    func status(_ status: CueStatus) {
        switch status {
        case .pasteboardChanged:
            perform(sync.macChanged())
        case .promisedDataWanted:
            perform(sync.macWantsData(changeCount: NSPasteboard.general.changeCount))
        default:
            break
        }
    }

    func received(_ contents: PasteboardContents) {
        perform(
            sync.listReceived(
                tag: contents.tag, names: contents.names,
                now: ProcessInfo.processInfo.systemUptime))
    }

    private func perform(_ action: ClipboardSync.Action) {
        switch action {
        case .none:
            break
        case .promise(let types):
            Log.clipboard.debug("Promising the Mac \(types.count) flavours.")
            session.sendPasteboard(
                types.map { PasteboardContents.Flavor(name: $0, data: Data()) }, promises: true)
        case .fetchList(let tag):
            session.fetchPasteboardFlavors(tag: tag)
        case .offer(let types):
            Log.clipboard.debug("Offering \(types.count) flavours of the Mac's clipboard.")
            let link = session.pasteboard
            hub.offer(types, from: id) { Self.data(link.fetchData(), types: types) }
        case .sendData(let types):
            sendData(types)
        case .withdraw:
            Log.clipboard.notice("The Mac asked for a copy this Mac no longer holds.")
            session.sendPasteboard([], promises: false)
        }
    }

    // The flavours of the pasteboard's first item, within the limits, and the session's origin;
    // an item without any goes empty, so that the Mac's paste ends. NSPasteboard is not
    // documented as safe off the main thread, so it is read here, which waits while macOS asks
    // the user whether Cue Screen may paste, or while another session's Mac sends data it
    // offered; the session's input queue encodes and sends what was read.
    private func sendData(_ types: [String]) {
        var flavors: [PasteboardContents.Flavor] = []
        if let item = NSPasteboard.general.pasteboardItems?.first {
            for type in types {
                if let data = item.data(forType: NSPasteboard.PasteboardType(type)) {
                    flavors.append(PasteboardContents.Flavor(name: type, data: data))
                }
            }
        }
        let kept = Set(ClipboardFlavors.fitting(flavors.map { ($0.name, $0.data.count) }))
        flavors.removeAll { !kept.contains($0.name) }
        if flavors.isEmpty {
            Log.clipboard.notice("Nothing of this Mac's clipboard could go to the Mac.")
        } else {
            Log.clipboard.debug("Sending the Mac the data of \(flavors.count) flavours.")
            let origin = sync.origin
            flavors.append(PasteboardContents.Flavor(name: origin, data: Data(origin.utf8)))
        }
        session.sendPasteboard(flavors, promises: false)
    }

    // The first item of the Mac's reply that has any of the flavours offered.
    private nonisolated static func data(_ contents: PasteboardContents?, types: [String])
        -> [String: Data]
    {
        guard let contents else {
            Log.clipboard.notice("The Mac did not send its clipboard in time.")
            return [:]
        }
        for item in contents.items {
            let flavors = item.filter { types.contains($0.name) && !$0.data.isEmpty }
            if !flavors.isEmpty {
                return Dictionary(flavors.map { ($0.name, $0.data) }) { first, _ in first }
            }
        }
        return [:]
    }
}
