import SwiftUI

struct MainView: View {
    let status: StatusModel
    @Bindable var editor: SettingsEditor

    var body: some View {
        Form {
            statusSection
            settingsSection
        }
        .formStyle(.grouped)
        .frame(width: 520)
        .fixedSize(horizontal: false, vertical: true)
        .onAppear {
            status.start()
            editor.reload()
        }
    }

    private var statusSection: some View {
        Section("Status") {
            Label(statusText, systemImage: statusSymbol)
            ForEach(status.displays) { row in
                LabeledContent {
                    Text(verbatim: sizeText(row))
                        .monospacedDigit()
                } label: {
                    HStack(spacing: 6) {
                        Text(kindText(row.kind))
                        if row.isMain {
                            Text("Main")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                }
            }
        }
    }

    private var settingsSection: some View {
        Section {
            Picker("Number of virtual displays", selection: $editor.draft.displayCount) {
                Text("One").tag(1)
                Text("Two").tag(2)
            }
            .pickerStyle(.segmented)
            DisplaySpecEditor(title: "Main display", spec: $editor.draft.main)
            if editor.draft.displayCount >= 2 {
                DisplaySpecEditor(title: "Second display", spec: $editor.draft.secondary)
            }
            ForEach(Array(editor.issues.enumerated()), id: \.offset) { _, issue in
                Label(issueText(issue), systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
            }
            if let note = accessNote {
                Label(note, systemImage: "lock")
                    .foregroundStyle(.secondary)
            }
            if let error = editor.saveError {
                Label(
                    String(localized: "The settings could not be saved: \(error)"),
                    systemImage: "xmark.octagon"
                )
                .foregroundStyle(.red)
            }
            if editor.showsBackgroundNote, status.status == .notAtConsole {
                Label(
                    "Saved. This session runs in the background, so its displays change after you log out and log in again; the session at the Mac's screen gets the new sizes at once.",
                    systemImage: "info.circle"
                )
                .foregroundStyle(.secondary)
            }
            HStack {
                Button("Restore Defaults") { editor.restoreDefaults() }
                    .disabled(editor.access != .editable || editor.draft == .default)
                Spacer()
                Button("Revert") { editor.revert() }
                    .disabled(!editor.hasChanges)
                Button("Apply") { editor.apply(atConsole: SystemQueries.isThisSessionAtConsole) }
                    .keyboardShortcut(.defaultAction)
                    .disabled(!editor.canApply)
            }
        } header: {
            Text("Virtual Displays")
        } footer: {
            VStack(alignment: .leading, spacing: 4) {
                Text(
                    "Sizes in points, as the Mac you connect from shows them in System Settings › Displays."
                )
                Text(
                    "Users logged in in the background get changed sizes after they log out and in again."
                )
                if editor.savedFileNeedsReplacing {
                    Text("The saved settings are invalid; the defaults are in use.")
                        .foregroundStyle(.red)
                }
            }
            .font(.caption)
            .foregroundStyle(.secondary)
        }
        .disabled(editor.access != .editable)
    }

    private var accessNote: String? {
        switch editor.access {
        case .editable: nil
        case .administratorOnly:
            String(localized: "Only an administrator can change these settings.")
        case .notInstalled:
            String(
                localized:
                    "The settings folder is missing. Install Cue: Detect & Display with its installer."
            )
        }
    }

    private var statusText: String {
        switch status.status {
        case .agentNotRunning:
            String(localized: "The background agent is not running.")
        case .notAtConsole:
            String(
                localized:
                    "This session runs in the background; the agent of the user at the screen takes care of the displays."
            )
        case .monitorInUse:
            String(localized: "A monitor is in use; the virtual displays have stepped aside.")
        case .virtualDisplaysInUse(let count):
            String(localized: "\(count) virtual displays are in use.")
        case .noVirtualDisplay:
            String(localized: "No virtual display is in use.")
        }
    }

    private var statusSymbol: String {
        switch status.status {
        case .agentNotRunning: "exclamationmark.triangle"
        case .notAtConsole: "person.2"
        case .monitorInUse: "display"
        case .virtualDisplaysInUse: "rectangle.on.rectangle"
        case .noVirtualDisplay: "rectangle.dashed"
        }
    }

    private func kindText(_ kind: DisplayClass) -> String {
        switch kind {
        case .cue: String(localized: "Virtual display")
        case .physical: String(localized: "Monitor")
        case .systemFallback: String(localized: "macOS stand-in display")
        }
    }

    private func sizeText(_ row: StatusModel.DisplayRow) -> String {
        "\(Int(row.points.width)) × \(Int(row.points.height))"
            + " (\(Int(row.pixels.width)) × \(Int(row.pixels.height)) px)"
    }

    private func issueText(_ issue: DisplaySettingsIssue) -> String {
        let minimum = DisplaySettings.minimumPoints
        let maximum = DisplaySettings.maximumPixels
        return switch issue {
        case .unsupportedDisplayCount:
            String(localized: "Choose one or two virtual displays.")
        case .unsupportedScale(let role):
            String(localized: "\(roleName(role)) needs a scale of 1× or 2×.")
        case .tooSmall(let role):
            String(
                localized:
                    "\(roleName(role)) is smaller than \(minimum.width) × \(minimum.height) points."
            )
        case .tooLarge(let role):
            String(
                localized:
                    "\(roleName(role)) is larger than \(maximum.width) × \(maximum.height) pixels.")
        case .oddPixelSize(let role):
            String(
                localized: "\(roleName(role)) needs an even number of pixels in both directions.")
        }
    }

    private func roleName(_ role: DisplayRole) -> String {
        switch role {
        case .main: String(localized: "The main display")
        case .secondary: String(localized: "The second display")
        }
    }
}

private struct DisplaySpecEditor: View {
    let title: LocalizedStringKey
    @Binding var spec: VirtualDisplaySpec

    var body: some View {
        LabeledContent(title) {
            HStack(spacing: 8) {
                TextField("Width", text: digits($spec.widthPoints))
                    .frame(width: 64)
                    .multilineTextAlignment(.trailing)
                Text(verbatim: "×")
                TextField("Height", text: digits($spec.heightPoints))
                    .frame(width: 64)
                    .multilineTextAlignment(.trailing)
                Picker("Scale", selection: $spec.scale) {
                    Text(verbatim: "1×").tag(1)
                    Text("2× (Retina)").tag(2)
                }
                .labelsHidden()
                .fixedSize()
            }
            .labelsHidden()
        }
    }

    // The value follows every keystroke, so that Apply, also on Return, sees what is typed; an
    // empty field is zero and shows up as too small.
    private func digits(_ value: Binding<Int>) -> Binding<String> {
        Binding(
            get: { value.wrappedValue == 0 ? "" : String(value.wrappedValue) },
            set: {
                value.wrappedValue = Int($0.filter(\.isASCII).filter(\.isNumber).prefix(5)) ?? 0
            }
        )
    }
}
