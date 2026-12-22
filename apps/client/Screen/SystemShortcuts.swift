import Darwin

// The system's own shortcuts — Command-Tab, Command-Space, Control-Space, Control and the
// arrows, the screenshot keys, the Mission Control key — reach the app as ordinary key events
// while the window server's global hot keys are off. That switch is private API of SkyLight,
// which Moonlight and SDL use as well: looked up at run time, and without it the shortcuts stay
// with this Mac. The app restores the mode on every way out it sees; after a crash the window
// server, which ties the mode to the app's connection, is expected to restore it (unverified).
enum SystemShortcuts {
    private typealias MainConnectionID = @convention(c) () -> Int32
    private typealias SetOperatingMode = @convention(c) (Int32, Int32) -> Int32

    // CGSGlobalHotKeyOperatingMode. Universal access keeps its shortcuts, such as the one
    // for VoiceOver.
    private static let enable: Int32 = 0
    private static let disableAllButUniversalAccess: Int32 = 2

    private static let functions: (MainConnectionID, SetOperatingMode)? = {
        // RTLD_DEFAULT, a macro Swift does not import: every image loaded, SkyLight among them.
        let everywhere = UnsafeMutableRawPointer(bitPattern: -2)
        guard let main = dlsym(everywhere, "CGSMainConnectionID"),
            let set = dlsym(everywhere, "CGSSetGlobalHotKeyOperatingMode")
        else { return nil }
        return (
            unsafeBitCast(main, to: MainConnectionID.self),
            unsafeBitCast(set, to: SetOperatingMode.self)
        )
    }()

    static var isAvailable: Bool { functions != nil }

    private(set) static var isHeld = false
    private static var failureLogged = false

    static func hold(_ held: Bool) {
        guard held != isHeld, let (connection, setMode) = functions else { return }
        let status = setMode(connection(), held ? disableAllButUniversalAccess : enable)
        if status == 0 {
            isHeld = held
        } else if !failureLogged {
            failureLogged = true
            Log.input.error("The system's shortcuts could not be switched: \(status)")
        }
    }
}
