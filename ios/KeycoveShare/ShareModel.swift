import SwiftUI
import KeycoveCore

/// The state behind the Share sheet: unlock (Face ID / Touch ID, else the master password), then a small form that saves
/// the shared page as a login (or updates the password of the one already saved for that site and username).
/// Light on purpose, like the AutoFill extension: no backdrop, no pictures, nothing of the app's own UI.
@MainActor
final class ShareModel: ObservableObject {
    enum Phase {
        case starting
        /// No vault on this iPhone yet.
        case missing
        case locked
        case form
        case saved
    }

    @Published private(set) var phase = Phase.starting
    @Published private(set) var busy = false
    @Published var error: String?

    // Unlocking
    @Published var unlockPassword = ""
    @Published var secretKeyText = ""
    @Published private(set) var canUseBiometrics = false
    @Published private(set) var needsSecretKey = false

    // The form
    @Published var title = ""
    @Published var website = ""
    @Published var username = ""
    @Published var password = ""
    @Published var notes = ""
    /// When a login for this site and username exists: update its password instead of adding another.
    @Published var updateExisting = true
    /// The logins already saved for the site.
    @Published private(set) var sameSite: [Item] = []
    /// The message shown after saving.
    @Published private(set) var savedText = ""

    private var content = SharedContent()
    private let done: () -> Void
    private let cancel: () -> Void

    init(done: @escaping () -> Void, cancel: @escaping () -> Void) {
        self.done = done
        self.cancel = cancel
    }

    func dismiss() { cancel() }

    /// What the sharing app handed over. Called before `start()`.
    func prefill(_ shared: SharedContent) {
        content = shared
        website = shared.url
        notes = shared.text
        title = shared.title
    }

    /// The saved login that this form would update: same site, same username.
    var existing: Item? {
        let name = username.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else { return nil }
        return sameSite.first { $0.subtitle.caseInsensitiveCompare(name) == .orderedSame }
    }

    /// Updating the saved login rather than adding a new one.
    var isUpdating: Bool { existing != nil && updateExisting }

    var canSave: Bool {
        !busy && !(username.trimmingCharacters(in: .whitespaces).isEmpty && password.isEmpty)
    }

    // MARK: Starting and unlocking

    func start() async {
        Shared.startVault()
        guard KeycoveCore.hasVault() else {
            phase = .missing
            return
        }
        needsSecretKey = Keys.secretKey() == nil
        if KeycoveCore.isUnlocked() {
            opened()
            return
        }
        phase = .locked
        canUseBiometrics = Biometric.canUnlock()
        if canUseBiometrics { await unlockWithBiometrics() }
    }

    func unlockWithBiometrics() async {
        guard !busy else { return }
        busy = true
        error = nil
        switch await Biometric.unlock() {
        case .unlocked:
            opened()
        case .fallback(let message):
            error = message
            canUseBiometrics = Biometric.canUnlock()
        }
        busy = false
    }

    func unlockWithPassword() async {
        guard !busy, !unlockPassword.isEmpty else { return }
        let key: String
        if let saved = Keys.secretKey() {
            key = saved
        } else if let typed = KeycoveCore.normalizeSecretKey(text: secretKeyText) {
            key = typed
        } else {
            error = L("bad_secret_key")
            return
        }
        busy = true
        error = nil
        let typed = Data(unlockPassword.utf8)
        do {
            try await Task.detached(priority: .userInitiated) {
                try KeycoveCore.unlock(password: typed, secretKey: key)
            }.value
            if Keys.secretKey() == nil { Keys.saveSecretKey(key) }
            unlockPassword = ""
            secretKeyText = ""
            opened()
        } catch {
            self.error = describe(error)
        }
        busy = false
    }

    // MARK: The form

    private func opened() {
        if title.trimmingCharacters(in: .whitespaces).isEmpty, !website.isEmpty {
            let named = KeycoveCore.siteName(url: website)
            title = named.isEmpty ? SharedParsing.fallbackTitle(for: website) : named
        }
        refreshSameSite()
        phase = .form
    }

    /// The saved logins for the address in the form (again when the address changes).
    func refreshSameSite() {
        let host = SharedParsing.host(of: website)
        guard !host.isEmpty else {
            sameSite = []
            return
        }
        sameSite = ((try? KeycoveCore.findLogins(webDomain: host, packageName: nil)) ?? []).filter { $0.kind == "login" && !$0.trashed }
    }

    func generate() {
        do {
            password = try KeycoveCore.generatePasswordWith(options: KeycoveCore.passwordOptions())
        } catch {
            self.error = describe(error)
        }
    }

    // MARK: Saving

    func save() {
        guard canSave else { return }
        busy = true
        error = nil
        let name = username.trimmingCharacters(in: .whitespaces)
        let address = website.trimmingCharacters(in: .whitespacesAndNewlines)
        let note = notes.trimmingCharacters(in: .whitespacesAndNewlines)
        do {
            if isUpdating, let found = existing {
                var input = try KeycoveCore.itemFull(id: found.id).input
                input.password = password
                if input.urls.isEmpty, !address.isEmpty { input.urls = [address] }
                if !note.isEmpty { input.notes = input.notes.isEmpty ? note : input.notes + "\n\n" + note }
                _ = try KeycoveCore.saveItem(input: input)
                savedText = L("ios_share_updated")
            } else {
                var input = try KeycoveCore.newItem(kind: "login")
                input.title = title.trimmingCharacters(in: .whitespaces)
                input.username = name
                input.password = password
                input.urls = address.isEmpty ? [] : [address]
                input.notes = note
                _ = try KeycoveCore.saveItem(input: input)
                savedText = L("ios_share_saved")
            }
            phase = .saved
            Task { [weak self] in
                try? await Task.sleep(nanoseconds: 900_000_000)
                self?.done()
            }
        } catch {
            self.error = describe(error)
            busy = false
        }
    }
}
