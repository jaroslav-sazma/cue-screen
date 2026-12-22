// Why a session ended, from the code of CueEnd in core/crates/ffi/include/cue_ffi.h: what the
// window tells the user in plain words.
nonisolated enum SessionEnd: Equatable, Sendable {
    case disconnected
    case wrongCredentials
    case notPermitted
    case keyChanged
    case keyNotTrusted
    case notTheMac
    case unreachable
    case notFound
    case timedOut
    case declined
    case notOffered
    case endedAtTheMac
    case connectionLost
    case incompatible
    case misunderstood
    case fellBehind
    case internalError
    case failed(code: UInt32)

    init(code: UInt32) {
        self =
            switch code {
            case 0: .disconnected
            case 1, 3: .incompatible
            case 2, 8: .declined
            case 4: .keyChanged
            case 5: .wrongCredentials
            case 6: .notPermitted
            case 7: .notTheMac
            case 9, 12: .misunderstood
            case 11, 102, 103: .connectionLost
            case 14: .notOffered
            case 100: .unreachable
            case 101: .timedOut
            case 104: .keyNotTrusted
            case 105: .fellBehind
            case 106: .internalError
            case 107: .endedAtTheMac
            case 108: .notFound
            default: .failed(code: code)
            }
    }

    // Worth a message: the user did not end the session.
    var isError: Bool { self != .disconnected && self != .keyNotTrusted }
}
