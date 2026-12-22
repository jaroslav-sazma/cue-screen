import AppKit
import Observation

// The app's state: the favourite Macs, the password store, and a session per account that was
// connected; several run at once, each with windows of its own.
@Observable
final class AppModel {
    static let shared = AppModel()

    enum Sheet: Identifiable, Equatable {
        case addMac
        case editMac(UUID)
        case addAccount(mac: UUID)
        case editAccount(UUID)
        case password(PasswordRequest)

        var id: String {
            switch self {
            case .addMac: "add"
            case .editMac(let id): "mac-\(id)"
            case .addAccount(let mac): "account-to-\(mac)"
            case .editAccount(let id): "account-\(id)"
            case .password(let request): "password-\(request.account)"
            }
        }
    }

    struct PasswordRequest: Equatable {
        let account: UUID
        // The Mac refused the password the Keychain had.
        let rejected: Bool
        let problem: String?
    }

    enum Removal: Identifiable, Equatable {
        case mac(UUID)
        case account(UUID)

        var id: String {
            switch self {
            case .mac(let id): "mac-\(id)"
            case .account(let id): "account-\(id)"
            }
        }
    }

    private(set) var library = FavoritesLibrary()
    // A problem with the favourites file, which the next good save clears, and one with the
    // Keychain, which stays until the user dismisses it.
    private(set) var fileProblem: String?
    private(set) var keychainProblem: String?
    private(set) var sessions: [UUID: SessionController] = [:]
    private(set) var keySessionID: UUID?
    // A password request, or Add a Mac from the menu, that comes while another sheet is open
    // waits for it to close.
    var sheet: Sheet? {
        didSet {
            if sheet == nil, !queuedRequests.isEmpty || addsMac {
                DispatchQueue.main.async { [weak self] in
                    MainActor.assumeIsolated { self?.presentQueuedRequest() }
                }
            }
        }
    }
    var removal: Removal?

    @ObservationIgnored let passwords: PasswordStore
    @ObservationIgnored let clipboard = ClipboardHub()
    @ObservationIgnored private(set) var renderer: Renderer?
    @ObservationIgnored private(set) var rendererFailure: RendererError?
    @ObservationIgnored private let file: FavoritesFile
    @ObservationIgnored var showMainWindow: () -> Void = {}
    @ObservationIgnored private var terminating = false
    @ObservationIgnored private var awaitingLocks = false
    // Sessions of removed accounts, dropped once they have ended.
    @ObservationIgnored private var removed: Set<UUID> = []
    @ObservationIgnored private var queuedRequests: [PasswordRequest] = []
    @ObservationIgnored private var addsMac = false
    // Accounts whose password is being read from the Keychain.
    @ObservationIgnored private var reading: Set<UUID> = []
    @ObservationIgnored private var sleepObserver: NSObjectProtocol?

    init(passwords: PasswordStore = KeychainPasswordStore()) {
        self.passwords = passwords
        if !passwords.isAvailable {
            Log.favorites.notice("This build cannot use the Keychain; passwords are not saved.")
        }
        let support = FileManager.default.urls(
            for: .applicationSupportDirectory, in: .userDomainMask)[0]
        file = FavoritesFile(folder: support.appending(path: "Cue Screen"))
        load()
        sleepObserver = NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.willSleepNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.localMacWillSleep() }
        }
        // The renderer is prepared while the user looks at the list; a session that is
        // quicker waits for it before it opens a window.
        Task { [weak self] in
            do throws(RendererError) {
                let renderer = try await Renderer.make()
                self?.renderer = renderer
            } catch {
                Log.render.error(
                    "Metal is not usable: \(String(describing: error), privacy: .public)")
                self?.rendererFailure = error
            }
            for session in self?.sessions.values.map(\.self) ?? [] {
                session.rendererChanged()
            }
        }
    }

    var keySession: SessionController? {
        keySessionID.flatMap { sessions[$0] }
    }

    var hasActiveSessions: Bool {
        sessions.values.contains(where: \.isActive)
    }

    func session(_ account: UUID) -> SessionController? {
        sessions[account]
    }

    private func controller(for account: UUID) -> SessionController? {
        if let session = sessions[account] { return session }
        guard let mac = library.mac(ofAccount: account) else { return nil }
        let session = SessionController(account: account, mac: mac.id, model: self)
        sessions[account] = session
        return session
    }

    private func load() {
        do {
            let decoded = try file.load()
            library = decoded.library
            for value in decoded.dropped {
                Log.favorites.error("Dropped \(value, privacy: .public): out of its limits.")
            }
        } catch {
            Log.favorites.error(
                "The favourites could not be read: \(Log.summary(error), privacy: .public)")
            fileProblem = String(
                localized:
                    "The list of your Macs could not be read. It is kept aside when you next change the list."
            )
        }
    }

    private func save() {
        do {
            try file.save(library)
            fileProblem = nil
        } catch {
            Log.favorites.error(
                "The favourites could not be saved: \(Log.summary(error), privacy: .public)")
            fileProblem = String(localized: "The list of your Macs could not be saved.")
        }
    }

    // MARK: Connecting

    // A build without the Keychain asks for the password every time. The Keychain is read off
    // the main thread, which a slow answer would otherwise hold.
    func connect(_ account: UUID) {
        guard let mac = library.mac(ofAccount: account), let entry = library.account(account),
            let session = controller(for: account), !session.isActive
        else { return }
        guard passwords.isAvailable else {
            present(PasswordRequest(account: account, rejected: false, problem: nil))
            return
        }
        guard reading.insert(account).inserted else { return }
        let key = mac.passwordKey(for: entry)
        let passwords = passwords
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let read = SecretBox()
            var failure: PasswordStoreError?
            do throws(PasswordStoreError) {
                read.bytes = try passwords.password(for: key)
            } catch {
                failure = error
            }
            DispatchQueue.main.async { [weak self] in
                MainActor.assumeIsolated {
                    self?.passwordRead(read, failure: failure, account: account, key: key)
                }
            }
        }
    }

    private func passwordRead(
        _ read: SecretBox, failure: PasswordStoreError?, account: UUID, key: PasswordKey
    ) {
        reading.remove(account)
        guard let mac = library.mac(ofAccount: account), let entry = library.account(account),
            mac.passwordKey(for: entry) == key, let session = controller(for: account),
            !session.isActive
        else { return }
        if let failure {
            Log.favorites.error(
                "The Keychain did not give the password: \(String(describing: failure), privacy: .public)"
            )
            present(
                PasswordRequest(
                    account: account, rejected: false,
                    problem: String(
                        localized: "The password saved in the Keychain could not be read.")))
        } else if var saved = read.bytes {
            read.bytes = nil
            start(session, mac: mac, account: entry, password: &saved, fromKeychain: true)
        } else {
            present(PasswordRequest(account: account, rejected: false, problem: nil))
        }
    }

    private func present(_ request: PasswordRequest) {
        if case .password(let shown) = sheet, shown.account == request.account { return }
        if sheet == nil {
            sheet = .password(request)
        } else if !queuedRequests.contains(where: { $0.account == request.account }) {
            queuedRequests.append(request)
        }
    }

    private func presentQueuedRequest() {
        while sheet == nil, !queuedRequests.isEmpty {
            let request = queuedRequests.removeFirst()
            if library.account(request.account) != nil {
                sheet = .password(request)
            }
        }
        if sheet == nil, addsMac {
            addsMac = false
            sheet = .addMac
        }
    }

    func addMac() {
        if sheet == nil {
            sheet = .addMac
        } else if sheet != .addMac {
            addsMac = true
        }
    }

    // From the password sheet.
    func connect(_ account: UUID, password: inout [UInt8], saves: Bool) {
        defer { password.withUnsafeMutableBufferPointer { $0.update(repeating: 0) } }
        guard let mac = library.mac(ofAccount: account), let entry = library.account(account),
            let session = controller(for: account), !session.isActive
        else { return }
        start(
            session, mac: mac, account: entry, password: &password, fromKeychain: false,
            saves: saves)
    }

    private func start(
        _ session: SessionController, mac: FavoriteMac, account: FavoriteAccount,
        password: inout [UInt8], fromKeychain: Bool, saves: Bool = false
    ) {
        defer { password.withUnsafeMutableBufferPointer { $0.update(repeating: 0) } }
        let request: ConnectRequest
        switch ConnectRequest.make(
            host: mac.host, port: mac.port, user: account.user, kind: account.kind,
            passwordBytes: password.count)
        {
        case .success(let made):
            request = made
        case .failure(let reason):
            session.show(problem: reason.message)
            return
        }
        let target = SessionTarget(
            request: request, kind: account.kind, display: account.display,
            locksOnDisconnect: account.locksScreen, bonjourName: mac.bonjourName,
            hardwareAddress: mac.macAddress, wakeNetwork: mac.wakeNetwork,
            pinnedKey: mac.pinnedKey, frames: account.frames)
        session.start(
            target, password: &password, quality: account.quality, fromKeychain: fromKeychain,
            savesPassword: saves)
    }

    func disconnect(_ account: UUID) {
        sessions[account]?.disconnect()
    }

    func setQuality(_ quality: QualityChoice, for account: UUID) {
        sessions[account]?.setQuality(quality)
        guard library.account(account)?.quality != quality else { return }
        library.setQuality(quality, ofAccount: account)
        save()
    }

    // MARK: What sessions report

    // Only while the account still has the host, port and user the session logged in with.
    func savePassword(_ password: [UInt8], key: PasswordKey) {
        let account = key.account
        guard let mac = library.mac(ofAccount: account), let entry = library.account(account),
            mac.passwordKey(for: entry) == key
        else { return }
        do {
            try passwords.setPassword(password, for: key)
        } catch {
            Log.favorites.error(
                "The Keychain did not save the password: \(String(describing: error), privacy: .public)"
            )
            sessions[account]?.show(
                problem: String(localized: "The password could not be saved in the Keychain."))
        }
    }

    func pin(_ key: [UInt8], macID: UUID, reachedAt host: String, port: UInt16) {
        if library.pin(key, for: macID, reachedAt: host, port: port) {
            save()
        }
    }

    func learn(
        _ address: MACAddress, on network: IPv4Network, macID: UUID, reachedAt host: String,
        port: UInt16
    ) {
        if library.learn(address, on: network, for: macID, reachedAt: host, port: port) {
            Log.wake.info("Learned the Mac's hardware address for Wake-on-LAN.")
            save()
        }
    }

    func remember(_ frames: [WindowRole: SavedFrame], account: UUID) {
        guard let entry = library.account(account) else { return }
        var changed = false
        for (role, frame) in frames where entry.frames[role] != frame {
            library.remember(frame, role: role, ofAccount: account)
            changed = true
        }
        if changed {
            save()
        }
    }

    func keyPromptAppeared() {
        showMainWindow()
        NSApp.requestUserAttention(.informationalRequest)
    }

    func keyChanged(_ session: SessionController, key: Bool) {
        if key {
            keySessionID = session.id
        } else if keySessionID == session.id {
            keySessionID = nil
        }
    }

    // What ended is shown in the main window, which comes back when it is closed and either the
    // session ended by itself or no other window is left.
    func sessionEnded(_ session: SessionController, reason: SessionEnd, hadWindows: Bool) {
        if keySessionID == session.id {
            keySessionID = nil
        }
        clipboard.withdraw(session.id)
        if removed.remove(session.id) != nil {
            sessions[session.id] = nil
        }
        if terminating {
            if awaitingLocks, !sessions.values.contains(where: { $0.phase == .locking }) {
                awaitingLocks = false
                NSApp.reply(toApplicationShouldTerminate: true)
            }
            return
        }
        if reason == .wrongCredentials, session.usedSavedPassword {
            present(PasswordRequest(account: session.id, rejected: true, problem: nil))
        }
        let othersShown = sessions.values.contains { $0.id != session.id && $0.hasWindows }
        if reason.isError || !othersShown || !hadWindows {
            showMainWindow()
            if reason.isError, !NSApp.isActive {
                NSApp.requestUserAttention(.informationalRequest)
            }
        }
    }

    // Quitting resets every connection; accounts that lock the Mac's screen get a moment first.
    func shouldTerminate() -> NSApplication.TerminateReply {
        terminating = true
        for session in sessions.values where session.isActive {
            session.disconnect()
        }
        guard sessions.values.contains(where: { $0.phase == .locking }) else {
            return .terminateNow
        }
        awaitingLocks = true
        return .terminateLater
    }

    // Accounts that lock the Mac's screen do so before this Mac sleeps, which holds off sleep
    // until each Mac shows its lock screen, for at most `ScreenLock.sleepWait`. The main queue
    // stands still meanwhile: the core's threads report the lock screens, and the shortcut goes
    // through the input queues.
    private func localMacWillSleep() {
        let locking = sessions.values.filter(\.locksOnDisconnect)
        guard !locking.isEmpty else { return }
        Log.session.info("Locking the Macs' screens before this Mac sleeps.")
        let group = DispatchGroup()
        for session in locking {
            session.lockBeforeSleep(joining: group)
        }
        _ = group.wait(timeout: .now() + ScreenLock.sleepWait)
        for session in locking {
            session.sleepWaitEnded()
        }
    }

    // MARK: Editing

    func forgetKey(macID: UUID) {
        if library.mac(macID)?.pinnedKey != nil {
            library.forgetKey(of: macID)
            save()
        }
        for session in sessions.values where session.macID == macID {
            session.keyForgotten()
        }
    }

    // A new Mac comes with its first account, whose password the Keychain keeps when given.
    func save(_ mac: FavoriteMac, password: String? = nil) {
        guard library.mac(mac.id) != nil || library.macs.count < FavoritesLibrary.maxMacs else {
            fileProblem = String(localized: "The list holds no more than 256 Macs.")
            return
        }
        var kept = Set<PasswordKey>()
        if let old = library.mac(mac.id) {
            for account in mac.accounts {
                if let previous = old.accounts.first(where: { $0.id == account.id }) {
                    let from = old.passwordKey(for: previous)
                    if !move(from: from, to: mac.passwordKey(for: account)) {
                        kept.insert(from)
                    }
                }
            }
        }
        // A Mac that screenctl pinned is trusted as a favourite too.
        let orphaned = library.save(mac, pinned: LegacyPins.key)
        save()
        if let account = mac.accounts.first, let password {
            store(password, key: mac.passwordKey(for: account))
        }
        purge(orphaned.subtracting(kept))
    }

    // An account's password: a new one replaces the saved one, nil leaves it, and an empty one
    // removes it.
    func save(_ account: FavoriteAccount, of macID: UUID, password: String?) {
        guard var mac = library.mac(macID) else { return }
        let old = library.account(account.id).map(mac.passwordKey)
        if let index = mac.accounts.firstIndex(where: { $0.id == account.id }) {
            mac.accounts[index] = account
        } else {
            guard mac.accounts.count < FavoritesLibrary.maxAccounts else {
                fileProblem = String(localized: "A Mac holds no more than 32 accounts.")
                return
            }
            mac.accounts.append(account)
        }
        let key = mac.passwordKey(for: account)
        var kept = Set<PasswordKey>()
        if let old, password == nil, !move(from: old, to: key) {
            kept.insert(old)
        }
        let orphaned = library.save(mac).subtracting(kept)
        save()
        if let password {
            if password.isEmpty {
                purge([key])
            } else {
                store(password, key: key)
            }
        }
        purge(orphaned)
    }

    var savesPasswords: Bool { passwords.isAvailable }

    func hasSavedPassword(account: UUID) -> Bool {
        guard passwords.isAvailable, let mac = library.mac(ofAccount: account),
            let entry = library.account(account)
        else { return false }
        return (try? passwords.hasPassword(for: mac.passwordKey(for: entry))) == true
    }

    func remove(_ removal: Removal) {
        switch removal {
        case .mac(let id):
            for session in sessions.values where session.macID == id {
                drop(session)
            }
            purge(library.remove(id))
        case .account(let id):
            guard var mac = library.mac(ofAccount: id) else { return }
            if let session = sessions[id] {
                drop(session)
            }
            mac.accounts.removeAll { $0.id == id }
            purge(library.save(mac))
        }
        save()
    }

    // A session that still runs ends first, the screen lock included, and goes when it has.
    private func drop(_ session: SessionController) {
        guard session.isActive else {
            sessions[session.id] = nil
            return
        }
        removed.insert(session.id)
        session.disconnect()
    }

    func dismissKeychainProblem() {
        keychainProblem = nil
    }

    // A Mac or an account given another address or name takes its saved password along; the
    // old item goes with the purge of what no account uses, unless the move failed, which keeps
    // it.
    private func move(from old: PasswordKey, to new: PasswordKey) -> Bool {
        guard old != new else { return true }
        do {
            guard var password = try passwords.password(for: old) else { return true }
            defer { password.withUnsafeMutableBufferPointer { $0.update(repeating: 0) } }
            try passwords.setPassword(password, for: new)
            return true
        } catch {
            Log.favorites.error(
                "The Keychain did not move a password: \(String(describing: error), privacy: .public)"
            )
            keychainProblem = String(
                localized:
                    "A saved password could not be moved to the account's new name, so it is asked for when you connect."
            )
            return false
        }
    }

    private func store(_ password: String, key: PasswordKey) {
        var bytes = Array(password.utf8)
        defer { bytes.withUnsafeMutableBufferPointer { $0.update(repeating: 0) } }
        do {
            try passwords.setPassword(bytes, for: key)
        } catch {
            Log.favorites.error(
                "The Keychain did not save the password: \(String(describing: error), privacy: .public)"
            )
            keychainProblem = String(
                localized: "The password could not be saved in the Keychain.")
        }
    }

    private func purge(_ keys: Set<PasswordKey>) {
        let failed = passwords.deletePasswords(keys)
        if !failed.isEmpty {
            Log.favorites.error("\(failed.count) passwords stayed in the Keychain.")
            keychainProblem = String(
                localized:
                    "Some saved passwords could not be removed from the Keychain. They stay on this Mac, where only Cue Screen can read them."
            )
        }
    }
}

// A password on its way from the Keychain's thread to the main thread, overwritten when no one
// took it.
nonisolated final class SecretBox: @unchecked Sendable {
    var bytes: [UInt8]?

    deinit {
        bytes?.withUnsafeMutableBufferPointer { $0.update(repeating: 0) }
    }
}
