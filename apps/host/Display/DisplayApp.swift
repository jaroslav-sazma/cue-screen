import SwiftUI

@main
struct DisplayApp: App {
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate
    @State private var status = StatusModel()
    @State private var editor = SettingsEditor()

    var body: some Scene {
        Window(Text(verbatim: "Cue Display"), id: "main") {
            MainView(status: status, editor: editor)
        }
        .windowResizability(.contentSize)
        .restorationBehavior(.disabled)
        .defaultLaunchBehavior(.presented)
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    // The window is the whole app: closing it quits, and the agent goes on in the background.
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}
