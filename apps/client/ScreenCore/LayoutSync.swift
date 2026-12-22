// The Mac reads keysyms by its own layout, so it is asked to switch to the local one when the
// session starts and whenever the local input source changes. Only that way: what the Mac selects
// itself, or keeps for want of the layout, neither switches this Mac nor makes it ask again.
// The protocol has no way back, so the input source the Mac reported first is asked for again
// when the user ends the session, unless the Mac has it already.
nonisolated struct LayoutSync: Equatable, Sendable {
    // How long a disconnect waits for the request to be written before it cuts the connection.
    static let restoreWait: Double = 0.5

    private(set) var sent: String?
    private(set) var macOriginal: String?
    private var reported = false
    // What the Mac reported since the last request, which it may not have switched to yet.
    private var macNow: String?
    private var askedBeforeReport: Set<String> = []
    private var started = false
    private var ended = false

    // Each returns the input source to ask the Mac for, if any.
    mutating func start(local: String?) -> String? {
        started = true
        return offer(local)
    }

    // An input method over the same layout changes nothing.
    mutating func localChanged(to local: String?) -> String? {
        offer(local)
    }

    // A first report of a source already asked for may be the switch itself, which leaves
    // nothing known to go back to.
    mutating func macReported(_ macSource: String) {
        macNow = macSource
        guard !reported else { return }
        reported = true
        if !askedBeforeReport.contains(macSource) {
            macOriginal = macSource
        }
        askedBeforeReport = []
    }

    func macDiffers(_ macSource: String) -> Bool {
        sent.map { $0 != macSource } ?? false
    }

    // Once; nothing is asked for after it.
    mutating func end() -> String? {
        guard !ended else { return nil }
        ended = true
        guard let sent, let macOriginal, macOriginal != sent, macOriginal != macNow else {
            return nil
        }
        return macOriginal
    }

    private mutating func offer(_ local: String?) -> String? {
        guard started, !ended, let local, local != sent else { return nil }
        sent = local
        macNow = nil
        if !reported {
            askedBeforeReport.insert(local)
        }
        return local
    }
}
