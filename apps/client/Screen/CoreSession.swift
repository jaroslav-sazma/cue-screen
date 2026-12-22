import CoreGraphics
import CueCore
import Foundation
import Synchronization
import os

nonisolated struct RemoteLayout: Equatable, Sendable {
    let framebuffer: CGSize
    let displays: [RemoteDisplay]
    // The Mac shows its lock screen.
    var isLockScreen = false
    // The session is on a virtual display or off the console, where the Mac sends a layout when
    // its screen locks but without the lock-screen flag (measured on macOS 27).
    var isOffConsole = false
}

// A pasteboard the Mac sent: the flavours of each item, with the data of those this Mac takes.
nonisolated struct PasteboardContents: Sendable {
    struct Flavor: Sendable {
        let name: String
        let data: Data
    }

    let tag: UInt32
    let items: [[Flavor]]

    var names: [String] { items.flatMap { $0.map(\.name) } }
}

nonisolated struct CursorImage: Sendable {
    let width: Int
    let height: Int
    let hotspot: CGPoint
    // Straight alpha: blue, green, red, alpha.
    let bgra: Data
}

// What the core reports, copied off its thread.
nonisolated enum CoreEvent: Sendable {
    case state(CueState)
    case serverKey([UInt8])
    case session(name: String, key: [UInt8], size: CGSize)
    case layout(RemoteLayout)
    case frameReady(OSSignpostIntervalState)
    case cursor(CursorImage)
    case status(CueStatus)
    case keyboard(source: String, secureInput: Bool)
    case pasteboard(PasteboardContents)
    case ended(code: UInt32, message: String)
}

// The context the core's callbacks get: they copy what they receive and hand it on at once.
nonisolated final class CoreEvents: Sendable {
    let deliver: @Sendable (CoreEvent) -> Void

    init(deliver: @escaping @Sendable (CoreEvent) -> Void) {
        self.deliver = deliver
    }
}

// The C callbacks run on the core's session thread; each copies its arguments, which are valid
// only for the call, and hands them on.
nonisolated enum CoreCallbacks {
    static func table() -> CueCallbacks {
        var table = CueCallbacks()
        table.state = { context, state in CoreCallbacks.send(context, .state(state)) }
        table.server_key = { context, key in
            CoreCallbacks.send(
                context, .serverKey(Array(UnsafeBufferPointer(start: key, count: 32))))
            return .defer
        }
        table.session = { context, info in
            let name = String(decoding: CoreCallbacks.bytes(info.pointee.name), as: UTF8.self)
            let key = Array(UnsafeBufferPointer(start: info.pointee.key, count: 32))
            let size = CGSize(width: Int(info.pointee.width), height: Int(info.pointee.height))
            CoreCallbacks.send(context, .session(name: name, key: key, size: size))
        }
        table.layout = { context, layout in
            CoreCallbacks.send(context, .layout(CoreCallbacks.remoteLayout(layout.pointee)))
        }
        table.frame_ready = { context in
            CoreCallbacks.send(context, .frameReady(Log.latency.beginInterval("Frame")))
        }
        table.cursor = { context, cursor in
            let cursor = cursor.pointee
            let count = Int(cursor.width) * Int(cursor.height) * 4
            CoreCallbacks.send(
                context,
                .cursor(
                    CursorImage(
                        width: Int(cursor.width), height: Int(cursor.height),
                        hotspot: CGPoint(x: Int(cursor.hotspot_x), y: Int(cursor.hotspot_y)),
                        bgra: Data(bytes: cursor.bgra, count: count))))
        }
        table.status = { context, status in CoreCallbacks.send(context, .status(status)) }
        table.keyboard = { context, source, secureInput in
            let source = String(decoding: CoreCallbacks.bytes(source), as: UTF8.self)
            CoreCallbacks.send(context, .keyboard(source: source, secureInput: secureInput))
        }
        table.pasteboard = { context, pasteboard in
            CoreCallbacks.send(context, .pasteboard(CoreCallbacks.contents(pasteboard.pointee)))
        }
        table.ended = { context, code, message in
            let message = String(decoding: CoreCallbacks.bytes(message), as: UTF8.self)
            CoreCallbacks.send(context, .ended(code: code.rawValue, message: message))
        }
        return table
    }

    private static func send(_ context: UnsafeMutableRawPointer?, _ event: CoreEvent) {
        guard let context else { return }
        Unmanaged<CoreEvents>.fromOpaque(context).takeUnretainedValue().deliver(event)
    }

    private static func bytes(_ bytes: CueBytes) -> UnsafeBufferPointer<UInt8> {
        UnsafeBufferPointer(start: bytes.data, count: bytes.data == nil ? 0 : bytes.len)
    }

    // Only the data of the flavours this Mac takes is copied, within the limits of one flavour
    // and of the whole.
    private static func contents(_ pasteboard: CuePasteboard) -> PasteboardContents {
        let items = UnsafeBufferPointer(
            start: pasteboard.items, count: pasteboard.items == nil ? 0 : pasteboard.item_count)
        var total = 0
        return PasteboardContents(
            tag: pasteboard.tag,
            items: items.map { item in
                let flavors = UnsafeBufferPointer(
                    start: item.flavors, count: item.flavors == nil ? 0 : item.flavor_count)
                return flavors.map { flavor in
                    let name = String(decoding: bytes(flavor.name), as: UTF8.self)
                    let data = bytes(flavor.data)
                    let wanted =
                        ClipboardFlavors.shared.contains(name)
                        && data.count <= ClipboardFlavors.maxFlavorBytes
                        && total + data.count <= ClipboardFlavors.maxTotalBytes
                    if wanted {
                        total += data.count
                    }
                    return PasteboardContents.Flavor(
                        name: name, data: wanted ? Data(buffer: data) : Data())
                }
            })
    }

    private static func remoteLayout(_ layout: CueLayout) -> RemoteLayout {
        let records = UnsafeBufferPointer(start: layout.displays, count: layout.display_count)
        return RemoteLayout(
            framebuffer: CGSize(
                width: Int(layout.framebuffer_width), height: Int(layout.framebuffer_height)),
            displays: records.map { record in
                RemoteDisplay(
                    id: record.id, isMain: record.flags & 1 != 0,
                    points: rect(record.points), framebuffer: rect(record.framebuffer))
            }, isLockScreen: layout.flags & 0x08 != 0, isOffConsole: layout.flags & 0x01 != 0)
    }

    private static func rect(_ rect: CueRect) -> CGRect {
        CGRect(
            x: Int(rect.x), y: Int(rect.y), width: Int(rect.width), height: Int(rect.height))
    }
}

// The core's handle, for the input queue.
nonisolated struct ClientHandle: @unchecked Sendable {
    let pointer: OpaquePointer
}

// A fetch of the Mac's pasteboard that a thread waits for: a local app pastes what the Mac
// offered, and AppKit asks for the data on whichever thread it pleases, the main thread too,
// whose windows then stand still until the reply or the timeout. The reply comes on the core's
// thread, which hands it over here without the main thread. Fetches go through the input queue,
// which the session drains before it frees the core's client, and none starts once the link is
// closed.
nonisolated final class PasteboardLink: Sendable {
    // Fetches of data take tags of their own, apart from the session's fetches of flavours.
    static let firstTag: UInt32 = 0x8000_0000
    static let timeout: Double = 5
    static let mainThreadTimeout: Double = 3

    private struct State {
        var client: ClientHandle?
        var closed = false
        var waiting: UInt32?
        var reply: PasteboardContents?
        var semaphore: DispatchSemaphore?
        var nextTag = PasteboardLink.firstTag
    }

    private let state: Mutex<State>
    private let queue: DispatchQueue

    init(queue: DispatchQueue) {
        state = Mutex(State())
        self.queue = queue
    }

    func attach(_ client: ClientHandle) {
        state.withLock { state in
            if !state.closed {
                state.client = client
            }
        }
    }

    func fetchData() -> PasteboardContents? {
        let semaphore = DispatchSemaphore(value: 0)
        let started = state.withLock { state -> Bool in
            guard let client = state.client, state.waiting == nil else { return false }
            let tag = state.nextTag
            state.nextTag = tag == UInt32.max ? Self.firstTag : tag + 1
            state.waiting = tag
            state.reply = nil
            state.semaphore = semaphore
            queue.async {
                _ = cue_client_pasteboard_fetch(client.pointer, false, tag)
            }
            return true
        }
        guard started else { return nil }
        let timeout = Thread.isMainThread ? Self.mainThreadTimeout : Self.timeout
        _ = semaphore.wait(timeout: .now() + timeout)
        return state.withLock { state in
            defer {
                state.waiting = nil
                state.reply = nil
                state.semaphore = nil
            }
            return state.reply
        }
    }

    // On the core's thread: true when a fetch waited for this reply.
    func fulfil(_ contents: PasteboardContents) -> Bool {
        state.withLock { state in
            guard state.waiting == contents.tag, state.reply == nil else { return false }
            state.reply = contents
            state.semaphore?.signal()
            return true
        }
    }

    // The Mac wants data the session promised before it answers: a wait would only time out.
    func interrupt() {
        state.withLock { _ = $0.semaphore?.signal() }
    }

    func close() {
        state.withLock { state in
            state.client = nil
            state.closed = true
            state.semaphore?.signal()
        }
    }
}

// One connection of the core. Its events arrive through `deliver`, on the core's thread; it
// is closed by `close`, or by its deinit as a safety net, which frees the core's client.
final class CoreSession {
    private var client: OpaquePointer?
    let pasteboard: PasteboardLink
    private let events: Unmanaged<CoreEvents>
    // Input writes to the connection and may block on a stalled one, never on the main thread.
    private let input: DispatchQueue
    private var openMove: CoalescingSlot<PointerMove>?
    private var openScroll: CoalescingSlot<ScrollStep>?

    struct Options {
        let request: ConnectRequest
        let kind: SessionKind
        let quality: QualityChoice
        let display: DisplayRequest
        let pinnedKey: [UInt8]?
        let watchesPasteboard: Bool
    }

    // The password is overwritten here once the core has its own copy.
    init?(
        _ options: Options, password: inout [UInt8],
        deliver: @escaping @Sendable (CoreEvent) -> Void
    ) {
        let input = DispatchQueue(label: "app.cue.screen.input", qos: .userInteractive)
        self.input = input
        let link = PasteboardLink(queue: input)
        pasteboard = link
        events = Unmanaged.passRetained(
            CoreEvents { event in
                switch event {
                case .pasteboard(let contents) where link.fulfil(contents):
                    return
                case .status(.promisedDataWanted):
                    link.interrupt()
                default:
                    break
                }
                deliver(event)
            })
        defer { password.withUnsafeMutableBufferPointer { $0.update(repeating: 0) } }
        let host = Array(options.request.host.utf8)
        let user = Array(options.request.user.utf8)
        let pinned = options.pinnedKey ?? []
        var table = CoreCallbacks.table()
        let context = events.toOpaque()
        client = host.withUnsafeBufferPointer { host in
            user.withUnsafeBufferPointer { user in
                password.withUnsafeBufferPointer { password in
                    pinned.withUnsafeBufferPointer { pinned in
                        var config = CueConfig(
                            host: CueBytes(data: host.baseAddress, len: host.count),
                            user: CueBytes(data: user.baseAddress, len: user.count),
                            password: CueBytes(data: password.baseAddress, len: password.count),
                            pinned_key: pinned.count == 32 ? pinned.baseAddress : nil,
                            port: options.request.port,
                            session: options.kind == .own ? .own : .console,
                            quality: Self.quality(options.quality),
                            display: Self.selection(options.display).selection,
                            display_id: Self.selection(options.display).id,
                            watch_pasteboard: options.watchesPasteboard)
                        return cue_client_new(&config, &table, context)
                    }
                }
            }
        }
        guard let client else {
            events.release()
            return nil
        }
        link.attach(ClientHandle(pointer: client))
    }

    private static func selection(_ request: DisplayRequest) -> (
        selection: CueDisplaySelection, id: UInt32
    ) {
        switch request {
        case .main: (.main, 0)
        case .all: (.all, 0)
        case .one(let id): (.one, id)
        }
    }

    static func quality(_ choice: QualityChoice) -> CueQuality {
        switch choice {
        case .full: .full
        case .adaptive: .adaptive
        }
    }

    func trustKey(_ trust: Bool) {
        guard let client else { return }
        _ = cue_client_trust_key(client, trust)
    }

    func pause() {
        guard let client else { return }
        _ = cue_client_pause(client)
    }

    func resume() {
        guard let client else { return }
        _ = cue_client_resume(client)
    }

    func select(_ request: DisplayRequest) {
        guard let client else { return }
        let selection = Self.selection(request)
        _ = cue_client_select_display(client, selection.selection, selection.id)
    }

    func setQuality(_ choice: QualityChoice) {
        guard let client else { return }
        _ = cue_client_set_quality(client, Self.quality(choice))
    }

    func watchPasteboard(_ watch: Bool) {
        sendInput("Pasteboard") { client in cue_client_pasteboard_watch(client, watch) }
    }

    func fetchPasteboardFlavors(tag: UInt32) {
        sendInput("Pasteboard") { client in cue_client_pasteboard_fetch(client, true, tag) }
    }

    // One item; flavours without data are promises.
    func sendPasteboard(_ flavors: [PasteboardContents.Flavor], promises: Bool) {
        sendInput("Pasteboard") { client in
            CoreInput.pasteboard(client, flavors, promises: promises)
        }
    }

    // Sends input on the input queue, in order. `send` calls one of the core's input functions.
    func sendInput(
        _ name: StaticString, _ send: @escaping @Sendable (OpaquePointer) -> CueResult
    ) {
        openMove = nil
        openScroll = nil
        enqueue(name, send)
    }

    // Moves that the queue has not sent yet are replaced by the latest one.
    func sendMove(_ move: PointerMove) {
        openScroll = nil
        if let openMove, openMove.offer(move, merge: { _, latest in latest }) { return }
        let slot = CoalescingSlot(move)
        openMove = slot
        enqueue("Pointer") { client in
            guard let move = slot.take() else { return .ok }
            return cue_client_pointer(client, move.point.x, move.point.y, move.buttons)
        }
    }

    // Scrolls of one stretch of a gesture that the queue has not sent yet go as their sum.
    func sendScroll(_ step: ScrollStep) {
        openMove = nil
        if let openScroll, openScroll.offer(step, merge: { $0.merged(with: $1) }) { return }
        let slot = CoalescingSlot(step)
        openScroll = slot
        enqueue("Scroll") { client in
            guard let step = slot.take() else { return .ok }
            return CoreInput.scroll(client, step)
        }
    }

    private func enqueue(
        _ name: StaticString, _ send: @escaping @Sendable (OpaquePointer) -> CueResult
    ) {
        guard let client else { return }
        let handle = ClientHandle(pointer: client)
        let interval = Log.latency.beginInterval(name)
        input.async {
            let result = send(handle.pointer)
            Log.latency.endInterval(name, interval)
            if result != .ok, result != .notConnected {
                Log.session.debug(
                    "The core did not send \(String(describing: name), privacy: .public): \(result.rawValue)"
                )
            }
        }
    }

    // The disconnect cuts off what the input queue has not written yet; a last message waits
    // for it here, at most `timeout`, on a connection that has stalled.
    func flushInput(timeout: Double) {
        guard client != nil else { return }
        let done = DispatchSemaphore(value: 0)
        input.async { done.signal() }
        _ = done.wait(timeout: .now() + timeout)
    }

    // No event is delivered once this returns. The disconnect ends a write the input queue may
    // be blocked in, so that waiting for the queue to drain, before the handle is freed, is
    // short.
    func close() {
        guard let client else { return }
        self.client = nil
        pasteboard.close()
        cue_client_disconnect(client)
        input.sync {}
        cue_client_free(client)
        events.release()
    }

    isolated deinit {
        close()
    }

    // The frame stays locked only for `body`, which copies what changed.
    func withFrame<T>(_ body: (CueFrame) -> T) -> T? {
        guard let client else { return nil }
        var frame = CueFrame()
        guard cue_client_lock_frame(client, &frame) else { return nil }
        defer { cue_client_unlock_frame(client) }
        return body(frame)
    }
}
