import SwiftUI

@main
struct ScreenApp: App {
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate

    var body: some Scene {
        Settings {
            SettingsView()
        }
        .commands {
            SessionCommands(model: AppModel.shared)
        }
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    private let mainWindow = MainWindow(model: AppModel.shared)

    func applicationWillFinishLaunching(_ notification: Notification) {
        UserDefaults.standard.register(defaults: [ClipboardHub.enabledKey: true])
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        AppModel.shared.showMainWindow = { [weak self] in self?.mainWindow.show() }
        InputCapture.shared.start()
        RemoteDisplayView.forwardKeyUps()
        mainWindow.show()
    }

    func applicationWillTerminate(_ notification: Notification) {
        InputCapture.shared.stop()
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        AppModel.shared.shouldTerminate()
    }

    // Closing the list of Macs quits the app, unless a session still runs: closing a window of a
    // session disconnects it, and the list comes back to say how it ended.
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        !AppModel.shared.hasActiveSessions
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool)
        -> Bool
    {
        if !flag {
            mainWindow.show()
        }
        return true
    }
}

// The list of Macs, an AppKit window so that the app can bring it back whenever a session needs
// to say something.
final class MainWindow {
    private let model: AppModel
    private var window: NSWindow?

    init(model: AppModel) {
        self.model = model
    }

    func show() {
        if window == nil {
            let hosting = NSHostingController(rootView: FavoritesView(model: model))
            hosting.sizingOptions = [.minSize]
            let window = NSWindow(contentViewController: hosting)
            window.title = "Cue Screen"
            window.styleMask = [.titled, .closable, .miniaturizable, .resizable]
            window.isReleasedWhenClosed = false
            window.tabbingMode = .disallowed
            window.setContentSize(NSSize(width: 560, height: 480))
            if !window.setFrameUsingName("Macs") {
                window.center()
            }
            window.setFrameAutosaveName("Macs")
            self.window = window
        }
        window?.makeKeyAndOrderFront(nil)
        NSApp.activate()
    }
}
