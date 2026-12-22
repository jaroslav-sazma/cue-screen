import Foundation

extension SessionEnd {
    var message: String {
        switch self {
        case .disconnected:
            String(localized: "Disconnected.")
        case .wrongCredentials:
            String(
                localized:
                    "The user name or password is wrong, or the account may not use Screen Sharing on this Mac."
            )
        case .notPermitted:
            String(
                localized:
                    "The password is right, but the account may not use Screen Sharing on this Mac."
            )
        case .keyChanged:
            String(
                localized:
                    "This Mac presented a different key than before. It may have been set up again, or another computer answers in its place. Connect only if you know why its key changed."
            )
        case .keyNotTrusted:
            String(
                localized:
                    "The Mac's key was not trusted, so neither the user name nor the password was sent to it."
            )
        case .notTheMac:
            String(
                localized:
                    "The computer could not prove that it knows the account's password, so it is not the Mac it claims to be."
            )
        case .unreachable:
            String(
                localized:
                    "The Mac could not be reached. Check its name or address, and that Screen Sharing is turned on."
            )
        case .notFound:
            String(
                localized:
                    "No Mac could be found under this name. Check the name or the address.")
        case .timedOut:
            String(localized: "The Mac did not answer in time.")
        case .declined:
            String(localized: "The Mac declined the session.")
        case .notOffered:
            String(localized: "The Mac does not offer this kind of session.")
        case .endedAtTheMac:
            String(localized: "The session was ended at the Mac.")
        case .connectionLost:
            String(localized: "The connection to the Mac was lost.")
        case .incompatible:
            String(
                localized:
                    "The computer at this address does not offer the Screen Sharing of macOS.")
        case .misunderstood:
            String(
                localized:
                    "The Mac sent something Cue Screen does not understand, so the session ended.")
        case .fellBehind:
            String(
                localized:
                    "This computer could not keep up with the picture the Mac sent, so the session ended."
            )
        case .internalError:
            String(localized: "Cue Screen failed unexpectedly and ended the session.")
        case .failed(let code):
            String(localized: "The session failed (error \(code)).")
        }
    }
}

extension ConnectRequest.Problem {
    var message: String {
        switch self {
        case .noHost: String(localized: "Enter the name or address of the Mac.")
        case .invalidHost: String(localized: "This is not the name or address of a Mac.")
        case .invalidPort:
            String(localized: "The port after the colon must be a number from 1 to 65535.")
        case .noUser: String(localized: "Enter the user name of an account on the Mac.")
        case .userTooLong:
            String(
                localized:
                    "The user name is too long: Screen Sharing takes at most 234 characters, fewer with accented letters."
            )
        case .userTooLongForOwnSession:
            String(
                localized:
                    "A session of your own takes a user name of at most 63 characters, fewer with accented letters."
            )
        case .passwordTooLongForOwnSession:
            String(
                localized:
                    "A session of your own takes a password of at most 63 characters, fewer with accented letters."
            )
        }
    }
}

extension RendererError {
    var message: String {
        switch self {
        case .noDevice:
            String(
                localized: "This computer cannot draw the remote screen: Metal is not available.")
        case .shaders:
            String(
                localized:
                    "This computer cannot draw the remote screen: the app's Metal shaders did not compile."
            )
        }
    }
}
