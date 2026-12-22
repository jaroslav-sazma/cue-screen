import SwiftUI

// Adds a Mac with its first account, or edits a Mac. Adding lists the Macs that offer Screen
// Sharing on the local network.
struct MacEditor: View {
    let model: AppModel
    let original: FavoriteMac?
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var address = ""
    @State private var bonjourName = ""
    @State private var hardware = ""
    @State private var user = NSUserName()
    @State private var password = ""
    @State private var savesPassword = false
    @State private var kind = SessionKind.own
    @State private var problem: String?
    @State private var nearby = NearbyMacs()
    @State private var resolver: BonjourResolver?

    var body: some View {
        VStack(spacing: 0) {
            Form {
                if original == nil {
                    Section("Macs Nearby") {
                        if nearby.names.isEmpty {
                            Text("Looking for Macs with Screen Sharing on this network…")
                                .foregroundStyle(.secondary)
                        }
                        ForEach(nearby.names, id: \.self) { service in
                            Button {
                                choose(service)
                            } label: {
                                Label(service, systemImage: "desktopcomputer")
                            }
                            .buttonStyle(.link)
                        }
                    }
                }
                Section {
                    TextField("Name", text: $name, prompt: Text(verbatim: bonjourName))
                    TextField("Address", text: $address, prompt: Text(verbatim: "mac.local"))
                } footer: {
                    Text("A name such as mac.local or an IP address, with :port if it is not 5900.")
                        .foregroundStyle(.secondary)
                }
                if original == nil {
                    Section("Account") {
                        TextField("User name", text: $user)
                        if model.savesPasswords {
                            SecureField("Password", text: $password)
                                .disabled(!savesPassword)
                            Toggle("Save the password in the Keychain", isOn: $savesPassword)
                        } else {
                            KeychainUnavailableNote()
                        }
                        Picker("Session", selection: $kind) {
                            Text("A session of my own").tag(SessionKind.own)
                            Text("The screen of the person at the Mac").tag(SessionKind.console)
                        }
                    }
                }
                Section {
                    TextField(
                        "Bonjour name", text: $bonjourName, prompt: Text("Not on this network"))
                    TextField(
                        "Hardware address", text: $hardware,
                        prompt: Text("Learned after the first connection"))
                } header: {
                    Text("Waking the Mac")
                } footer: {
                    Text(
                        "Connecting wakes a sleeping Mac: through the Bonjour Sleep Proxy of an Apple TV or HomePod on its network, and with Wake-on-LAN to its hardware address, which Cue Screen learns by itself when the Mac is on the same network. Wake-on-LAN goes only to the network where Cue Screen last found the Mac."
                    )
                    .foregroundStyle(.secondary)
                }
                if let problem {
                    Label(problem, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                }
            }
            .formStyle(.grouped)
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button(action: save) {
                    if original == nil {
                        Text("Add")
                    } else {
                        Text("Save")
                    }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(address.trimmingCharacters(in: .whitespaces).isEmpty)
            }
            .padding()
        }
        .frame(width: 520, height: original == nil ? 640 : 420)
        .onAppear {
            if let original {
                name = original.name
                address = ConnectRequest.address(host: original.host, port: original.port)
                bonjourName = original.bonjourName ?? ""
                hardware = original.macAddress?.string ?? ""
            } else {
                nearby.start()
            }
        }
        .onDisappear {
            nearby.stop()
            resolver?.cancel()
            resolver = nil
        }
    }

    private func choose(_ service: String) {
        bonjourName = service
        if name.isEmpty {
            name = service
        }
        resolver?.cancel()
        resolver = BonjourResolver(name: service, timeout: 5) { found in
            resolver = nil
            guard let found else {
                problem = String(localized: "The Mac could not be found on this network.")
                return
            }
            problem = nil
            address = ConnectRequest.address(host: found.host, port: found.port)
        }
    }

    private func save() {
        let parsed = ConnectRequest.make(
            host: address, user: original == nil ? user : "-",
            kind: original == nil ? kind : .console,
            passwordBytes: original == nil ? password.utf8.count : 0)
        let request: ConnectRequest
        switch parsed {
        case .success(let made):
            request = made
        case .failure(let reason):
            problem = reason.message
            return
        }
        let trimmedHardware = hardware.trimmingCharacters(in: .whitespaces)
        let hardwareAddress = MACAddress(string: trimmedHardware)
        guard trimmedHardware.isEmpty || hardwareAddress != nil else {
            problem = String(
                localized:
                    "The hardware address is six pairs of hex digits, such as a4:83:e7:01:02:03.")
            return
        }
        let service = bonjourName.trimmingCharacters(in: .whitespaces)
        guard service.utf8.count <= FavoritesCodec.maxBonjourBytes else {
            problem = String(localized: "A Bonjour name has at most 63 bytes.")
            return
        }
        // What changed meanwhile, a key pinned or a hardware address learned, stays unless the
        // user changed that field.
        var mac: FavoriteMac
        if let original {
            guard let current = model.library.mac(original.id) else {
                dismiss()
                return
            }
            mac = current
        } else {
            mac = FavoriteMac(id: UUID(), name: "", host: request.host)
        }
        let newName = String(
            name.trimmingCharacters(in: .whitespaces).prefix(FavoritesCodec.maxNameLength))
        if original?.name != newName {
            mac.name = newName
        }
        if original?.host != request.host || original?.port != request.port {
            mac.host = request.host
            mac.port = request.port
        }
        let bonjour = service.isEmpty ? nil : service
        if original?.bonjourName != bonjour {
            mac.bonjourName = bonjour
        }
        if original?.macAddress != hardwareAddress {
            mac.macAddress = hardwareAddress
            mac.wakeNetwork = nil
        }
        if original == nil {
            mac.accounts = [FavoriteAccount(id: UUID(), user: request.user, kind: kind)]
            model.save(
                mac,
                password: model.savesPasswords && savesPassword && !password.isEmpty
                    ? password : nil)
        } else {
            model.save(mac)
        }
        password = ""
        dismiss()
    }
}

// Adds or edits an account. Its password stays in the Keychain unless a new one is typed or
// saving it is turned off.
struct AccountEditor: View {
    let model: AppModel
    let macID: UUID
    let original: FavoriteAccount?
    @Environment(\.dismiss) private var dismiss
    @State private var user = NSUserName()
    @State private var password = ""
    @State private var savesPassword = false
    @State private var hasSavedPassword = false
    @State private var kind = SessionKind.own
    @State private var quality = QualityChoice.adaptive
    @State private var display = DisplayChoice.automatic
    @State private var locks = false
    @State private var problem: String?

    var body: some View {
        VStack(spacing: 0) {
            Form {
                Section {
                    TextField("User name", text: $user)
                    if model.savesPasswords {
                        SecureField(
                            "Password", text: $password,
                            prompt: hasSavedPassword
                                ? Text("Saved in the Keychain") : Text("Asked when connecting")
                        )
                        .disabled(!savesPassword)
                        Toggle("Save the password in the Keychain", isOn: $savesPassword)
                    } else {
                        KeychainUnavailableNote()
                    }
                    Picker("Session", selection: $kind) {
                        Text("A session of my own").tag(SessionKind.own)
                        Text("The screen of the person at the Mac").tag(SessionKind.console)
                    }
                }
                Section {
                    Picker("Quality", selection: $quality) {
                        Text("Adaptive: smooth motion").tag(QualityChoice.adaptive)
                        Text("Full: lossless, slower to redraw").tag(QualityChoice.full)
                    }
                    Picker("Displays", selection: $display) {
                        Text("Automatic").tag(DisplayChoice.automatic)
                        Text("Only the main display").tag(DisplayChoice.main)
                        Text("Only the second display").tag(DisplayChoice.second)
                    }
                } footer: {
                    Text(
                        "Automatically, one monitor here shows the Mac's main display, and two or more show its second display too, each on a monitor of its own."
                    )
                    .foregroundStyle(.secondary)
                }
                if kind == .own {
                    Section {
                        Toggle("Lock the Mac's screen when disconnecting", isOn: $locks)
                    } footer: {
                        Text(
                            "Before it disconnects, and before this Mac goes to sleep, Cue Screen presses Control-Command-Q on the Mac, the shortcut that locks its screen. A connection that is lost cannot lock it."
                        )
                        .foregroundStyle(.secondary)
                    }
                }
                if let problem {
                    Label(problem, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                }
            }
            .formStyle(.grouped)
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button(action: save) {
                    if original == nil {
                        Text("Add")
                    } else {
                        Text("Save")
                    }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(user.trimmingCharacters(in: .whitespaces).isEmpty)
            }
            .padding()
        }
        .frame(width: 480, height: 520)
        .onAppear {
            guard let original else { return }
            user = original.user
            kind = original.kind
            quality = original.quality
            display = original.display
            locks = original.locksOnDisconnect
            hasSavedPassword = model.hasSavedPassword(account: original.id)
            savesPassword = hasSavedPassword
        }
    }

    private func save() {
        guard let mac = model.library.mac(macID) else { return }
        switch ConnectRequest.make(
            host: mac.host, port: mac.port, user: user, kind: kind,
            passwordBytes: password.utf8.count)
        {
        case .success(let request):
            let account = FavoriteAccount(
                id: original?.id ?? UUID(), user: request.user, kind: kind, quality: quality,
                display: display, locksOnDisconnect: kind == .own && locks,
                frames: original.flatMap { model.library.account($0.id)?.frames } ?? [:])
            let newPassword: String? =
                if !model.savesPasswords {
                    nil
                } else if savesPassword {
                    password.isEmpty ? nil : password
                } else {
                    hasSavedPassword ? "" : nil
                }
            model.save(account, of: macID, password: newPassword)
            password = ""
            dismiss()
        case .failure(let reason):
            problem = reason.message
        }
    }
}

// The password of an account the Keychain does not have, or whose saved one the Mac refused.
struct PasswordSheet: View {
    let model: AppModel
    let request: AppModel.PasswordRequest
    @Environment(\.dismiss) private var dismiss
    @State private var password = ""
    @State private var savesPassword = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(title).font(.headline)
            if request.rejected {
                Text("The Mac did not accept the password saved in the Keychain.")
                    .foregroundStyle(.secondary)
            }
            if let problem = request.problem {
                Label(problem, systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
            }
            SecureField("Password", text: $password)
            if model.savesPasswords {
                Toggle("Save the password in the Keychain", isOn: $savesPassword)
            } else {
                KeychainUnavailableNote()
            }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Connect", action: connect)
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 400)
    }

    private var title: String {
        let user = model.library.account(request.account)?.user ?? ""
        let mac = model.library.mac(ofAccount: request.account)?.title ?? ""
        return String(localized: "The password of \(user) on \(mac)")
    }

    private func connect() {
        var secret = Array(password.utf8)
        password = ""
        model.connect(
            request.account, password: &secret, saves: model.savesPasswords && savesPassword)
        dismiss()
    }
}

struct KeychainUnavailableNote: View {
    var body: some View {
        Text(
            "This build cannot use the Keychain, so the password is asked for at every connection."
        )
        .font(.callout)
        .foregroundStyle(.secondary)
    }
}
