import SwiftUI

// The main window: the favourite Macs, each with its accounts, and what each account's session
// is doing.
struct FavoritesView: View {
    @Bindable var model: AppModel

    var body: some View {
        VStack(spacing: 0) {
            if let problem = model.fileProblem {
                Label(problem, systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(10)
                Divider()
            }
            if let problem = model.keychainProblem {
                HStack(alignment: .firstTextBaseline) {
                    Label(problem, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                    Spacer()
                    Button("Dismiss") { model.dismissKeychainProblem() }
                }
                .padding(10)
                Divider()
            }
            if model.library.macs.isEmpty {
                ContentUnavailableView {
                    Label("No Macs Yet", systemImage: "desktopcomputer")
                } description: {
                    Text(
                        "Add a Mac with Screen Sharing turned on, then connect to it with one click."
                    )
                } actions: {
                    Button("Add a Mac…") { model.sheet = .addMac }
                }
            } else {
                List {
                    ForEach(model.library.macs) { mac in
                        Section {
                            ForEach(mac.accounts) { account in
                                AccountRow(model: model, mac: mac, account: account)
                            }
                            if mac.accounts.isEmpty {
                                Text("No accounts yet.").foregroundStyle(.secondary)
                            }
                        } header: {
                            MacHeader(model: model, mac: mac)
                        }
                    }
                }
                .listStyle(.inset)
            }
            if InputCapture.shared.shortcutsStayLocal, model.hasActiveSessions {
                Divider()
                Label(
                    "This version of macOS does not let Cue Screen take the system's shortcuts, so Command-Tab, Command-Space and the like stay with this Mac.",
                    systemImage: "info.circle"
                )
                .foregroundStyle(.secondary)
                .padding(10)
            }
            Divider()
            HStack {
                Button("Add a Mac…") { model.sheet = .addMac }
                Spacer()
            }
            .padding(10)
        }
        .frame(minWidth: 480, minHeight: 300)
        .sheet(item: $model.sheet) { sheet in
            switch sheet {
            case .addMac:
                MacEditor(model: model, original: nil)
            case .editMac(let id):
                MacEditor(model: model, original: model.library.mac(id))
            case .addAccount(let mac):
                AccountEditor(model: model, macID: mac, original: nil)
            case .editAccount(let id):
                if let mac = model.library.mac(ofAccount: id) {
                    AccountEditor(model: model, macID: mac.id, original: model.library.account(id))
                }
            case .password(let request):
                PasswordSheet(model: model, request: request)
            }
        }
        .confirmationDialog(
            removalTitle, isPresented: Binding(get: { model.removal != nil }, set: { _ in }),
            presenting: model.removal
        ) { removal in
            Button("Remove", role: .destructive) {
                model.remove(removal)
                model.removal = nil
            }
            Button("Cancel", role: .cancel) { model.removal = nil }
        } message: { _ in
            if model.savesPasswords {
                Text("Its saved passwords are removed from the Keychain too.")
            }
        }
        .alert(
            "Trust this Mac?",
            // The buttons answer. Return and Escape cancel; trusting takes a click.
            isPresented: Binding(get: { keyPromptSession != nil }, set: { _ in }),
            presenting: keyPromptSession
        ) { session in
            Button("Trust") { session.answerKeyPrompt(trust: true) }
            Button("Cancel", role: .cancel) { session.answerKeyPrompt(trust: false) }
                .keyboardShortcut(.defaultAction)
        } message: { session in
            if let prompt = session.keyPrompt {
                Text(
                    "This is the first connection to \(prompt.address). Its key is \(prompt.fingerprint). Later connections are checked against this key, so trust it only if you expect this Mac at this address."
                )
            }
        }
    }

    private var keyPromptSession: SessionController? {
        model.sessions.values.filter { $0.keyPrompt != nil }.min {
            $0.id.uuidString < $1.id.uuidString
        }
    }

    private var removalTitle: String {
        switch model.removal {
        case .mac(let id):
            let name = model.library.mac(id)?.title ?? ""
            return String(localized: "Remove \(name)?")
        case .account(let id):
            let user = model.library.account(id)?.user ?? ""
            return String(localized: "Remove the account \(user)?")
        case nil:
            return ""
        }
    }
}

private struct MacHeader: View {
    let model: AppModel
    let mac: FavoriteMac

    var body: some View {
        HStack {
            Text(mac.title).font(.headline)
            if !mac.name.isEmpty {
                Text(verbatim: address).foregroundStyle(.secondary)
            }
            Spacer()
            Menu {
                Button("Edit Mac…") { model.sheet = .editMac(mac.id) }
                Button("Add an Account…") { model.sheet = .addAccount(mac: mac.id) }
                    .disabled(mac.accounts.count >= FavoritesLibrary.maxAccounts)
                Divider()
                Button("Remove Mac…", role: .destructive) { model.removal = .mac(mac.id) }
            } label: {
                Image(systemName: "ellipsis.circle")
                    .accessibilityLabel(Text("Actions for \(mac.title)"))
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
        }
    }

    private var address: String {
        ConnectRequest.address(host: mac.host, port: mac.port)
    }
}

private struct AccountRow: View {
    let model: AppModel
    let mac: FavoriteMac
    let account: FavoriteAccount

    private var session: SessionController? { model.session(account.id) }

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    Text(verbatim: account.user)
                    Text(kind).foregroundStyle(.secondary)
                }
                SessionStatus(model: model, mac: mac, session: session)
            }
            Spacer()
            if session?.isActive == true {
                if session?.hasWindows == true {
                    Button("Show") { session?.showWindows() }
                }
                Button("Disconnect") { model.disconnect(account.id) }
                    .disabled(session?.phase == .locking)
            } else {
                Button("Connect") { model.connect(account.id) }
            }
            Menu {
                Button("Edit Account…") { model.sheet = .editAccount(account.id) }
                Button("Remove Account…", role: .destructive) {
                    model.removal = .account(account.id)
                }
            } label: {
                Image(systemName: "ellipsis.circle")
                    .accessibilityLabel(Text("Actions for \(account.user)"))
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
        }
        .padding(.vertical, 2)
    }

    private var kind: LocalizedStringKey {
        account.kind == .own ? "own session" : "the person at the Mac"
    }
}

private struct SessionStatus: View {
    let model: AppModel
    let mac: FavoriteMac
    let session: SessionController?

    var body: some View {
        if let session {
            Group {
                if let notice = session.notice {
                    Label(notice, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                }
                phase(session)
                if case .ended(.keyChanged) = session.phase {
                    Button("Forget the Saved Key") { model.forgetKey(macID: mac.id) }
                }
            }
            .font(.callout)
        }
    }

    @ViewBuilder private func phase(_ session: SessionController) -> some View {
        switch session.phase {
        case .idle:
            EmptyView()
        case .waking:
            Label("Waking the Mac…", systemImage: "powersleep")
        case .connecting:
            Label("Connecting…", systemImage: "network")
        case .loggingIn:
            Label("Logging in…", systemImage: "lock")
        case .awaitingApproval:
            Label("Waiting for the person at the Mac to accept…", systemImage: "person.wave.2")
        case .reconnecting:
            Label("Logging in to a session of your own…", systemImage: "lock")
        case .streaming:
            Label(
                "Connected to \(session.macName ?? mac.host).", systemImage: "checkmark.circle")
        case .notResponding:
            Label("The Mac is not responding.", systemImage: "exclamationmark.triangle")
                .foregroundStyle(.orange)
        case .locking:
            Label("Locking the Mac's screen…", systemImage: "lock")
        case .ended(let reason):
            Label(
                reason.message,
                systemImage: reason.isError ? "xmark.octagon" : "info.circle"
            )
            .foregroundStyle(reason.isError ? .red : .secondary)
        }
    }
}
