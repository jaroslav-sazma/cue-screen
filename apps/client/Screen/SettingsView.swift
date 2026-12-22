import AppKit
import ApplicationServices
import SwiftUI

struct SettingsView: View {
    @AppStorage(InputCapture.gesturesKey) private var sendsGestures = false
    @AppStorage(ClipboardHub.enabledKey) private var sharesClipboard = true
    @State private var explainsPermission = false
    private let capture = InputCapture.shared

    var body: some View {
        Form {
            Section {
                Toggle("Share the clipboard with the Mac", isOn: $sharesClipboard)
            } footer: {
                VStack(alignment: .leading, spacing: 8) {
                    Text(
                        "What you copy here can be pasted on the Mac, and what you copy on the Mac can be pasted here: text, rich text, HTML, links and images. The contents go over only when something pastes them, and never what an app marks as a password."
                    )
                    Text(
                        "When the Mac pastes what you copied here, macOS may ask whether Cue Screen may paste from the app you copied it in. To stop the question, allow Cue Screen in System Settings › Privacy & Security › Paste from Other Apps."
                    )
                    if sharesClipboard, NSPasteboard.general.accessBehavior == .alwaysDeny {
                        Label(
                            "macOS does not let Cue Screen read what you copy, so the Mac can paste only what it copied itself.",
                            systemImage: "exclamationmark.triangle")
                    }
                    Button("Open Paste from Other Apps Settings") { open("Privacy_Pasteboard") }
                }
                .foregroundStyle(.secondary)
            }
            Section {
                Toggle(
                    "Send Mission Control and space-switching gestures to the Mac",
                    isOn: Binding(get: { sendsGestures }, set: turnGestures))
            } footer: {
                Text(
                    "While a session window is in full screen, the swipe up for Mission Control (with three or four fingers, as System Settings has it) shows Mission Control on the Mac, and swiping left or right switches the Mac's spaces; a swipe down then does nothing. This needs the Accessibility permission, which Cue Screen uses for nothing else."
                )
                .foregroundStyle(.secondary)
            }
            if sendsGestures, let problem = capture.tapProblem {
                Section {
                    problemRow(problem)
                }
            }
            Section {
                Text(
                    "While a session window is in front, the keyboard's shortcuts — Command-Tab and Command-Space among them — go to the Mac. F1 stays with this Mac: it switches the window to full screen and back. The app's menus, the Session menu with Disconnect among them, are still there with the pointer."
                )
                .foregroundStyle(.secondary)
                if capture.shortcutsStayLocal {
                    Label(
                        "This version of macOS does not let Cue Screen take the system's shortcuts, so Command-Tab, Command-Space and the like stay with this Mac.",
                        systemImage: "info.circle")
                }
            }
        }
        .formStyle(.grouped)
        .frame(width: 480)
        .fixedSize(horizontal: false, vertical: true)
        .onAppear { capture.refresh() }
        .alert("Allow Accessibility?", isPresented: $explainsPermission) {
            Button("Continue") {
                sendsGestures = true
                capture.requestAccessibility()
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text(
                "macOS keeps these gestures for itself unless an app with the Accessibility permission takes them. Cue Screen takes only these swipes, only while a session window is in full screen, and sends the Mac the keys of Mission Control and of the spaces in their place. macOS asks next; you can turn the permission off at any time in System Settings › Privacy & Security › Accessibility."
            )
        }
    }

    private func turnGestures(_ on: Bool) {
        if on, !AXIsProcessTrusted() {
            explainsPermission = true
        } else {
            sendsGestures = on
        }
    }

    @ViewBuilder private func problemRow(_ problem: GestureTapProblem) -> some View {
        switch problem {
        case .notTrusted:
            Label(
                "Cue Screen does not have the Accessibility permission, so the gestures stay with this Mac.",
                systemImage: "exclamationmark.triangle")
            Button("Open Accessibility Settings") { open("Privacy_Accessibility") }
            Text(
                "If you have just allowed it, Cue Screen may see the permission only after it is relaunched."
            )
            .foregroundStyle(.secondary)
            relaunchButton
        case .inputMonitoringDenied:
            Label(
                "Input Monitoring is turned off for Cue Screen, and macOS may keep the gestures from it. Turn it on to send them.",
                systemImage: "exclamationmark.triangle")
            Button("Open Input Monitoring Settings") { open("Privacy_ListenEvent") }
        case .needsRelaunch:
            Label(
                "macOS lets Cue Screen take the gestures only after it is relaunched, as the Accessibility permission came while it was running.",
                systemImage: "exclamationmark.triangle")
            relaunchButton
        case .failed:
            Label(
                "macOS did not let Cue Screen take the gestures, so they stay with this Mac.",
                systemImage: "exclamationmark.triangle")
        }
    }

    @ViewBuilder private var relaunchButton: some View {
        Button("Relaunch Cue Screen") { capture.relaunch() }
            .disabled(capture.relaunching)
        if AppModel.shared.hasActiveSessions {
            Text("Relaunching ends the sessions that are open.")
                .foregroundStyle(.secondary)
        }
    }

    private func open(_ pane: String) {
        let address = "x-apple.systempreferences:com.apple.preference.security?\(pane)"
        if let url = URL(string: address) {
            NSWorkspace.shared.open(url)
        }
    }
}
