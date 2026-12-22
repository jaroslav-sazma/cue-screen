import SwiftUI

// The menu commands of a session apply to the one whose window is key. While its view has the
// keyboard every shortcut goes to the Mac, so these are chosen with the pointer.
struct SessionCommands: Commands {
    let model: AppModel

    var body: some Commands {
        CommandGroup(replacing: .newItem) {
            Button("Add a Mac…") {
                model.showMainWindow()
                model.addMac()
            }
            .keyboardShortcut("n")
            Button("Show Your Macs") { model.showMainWindow() }
                .keyboardShortcut("0")
        }
        CommandMenu("Session") {
            let session = model.keySession
            Button("Disconnect") { session?.disconnect() }
                .disabled(session?.isActive != true)
            Button {
                session?.switchDisplay()
            } label: {
                if session?.showsSecond == true {
                    Text("Show the Main Display")
                } else {
                    Text("Show the Second Display")
                }
            }
            .disabled(session?.canSwitchDisplay != true)
            Picker(
                "Quality",
                selection: Binding(
                    get: { session?.quality ?? .adaptive },
                    set: { quality in
                        if let session {
                            model.setQuality(quality, for: session.id)
                        }
                    })
            ) {
                Text("Adaptive: smooth motion").tag(QualityChoice.adaptive)
                Text("Full: lossless, slower to redraw").tag(QualityChoice.full)
            }
            .disabled(session == nil)
        }
    }
}
