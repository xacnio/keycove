import SwiftUI
import KeycoveCore

/// The state behind the Share sheet: unlock (Face ID / Touch ID, else the master password), then a small form that saves
/// the shared page as a login (or updates the password of the one already saved for that site and username), by the
/// core's capture rules as every app saves a login it saw (`SaveLogin`, the AutoFill save sheet's path too).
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
    /// What saving would do, by the core's rules: `add`, `update` (login `id` gets the new password), `same` (it already
    /// has it), `never` (a new login on a site the person said never to save logins for) or `none` (no password). Nil
    /// until the vault is open.
    @Published private(set) var offer: SaveOffer?
    /// The message shown after saving.
    @Published private(set) var savedText = ""

    private var content = SharedContent()
    /// The last password the generator filled in: saved as it is, it goes into the generator's history.
    private var generated: String?
    private var ready = false
    /// The address, username (trimmed) and password `offer` answers.
    private var offered: [String] = []
    /// The question about the form as it is now, while the person types.
    private var asking: Task<Void, Never>?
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

    /// The address in the form, trimmed; empty for none.
    private var address: String { website.trimmingCharacters(in: .whitespacesAndNewlines) }

    /// A login for this site with this username (the stored one, trimmed, any case) is saved already: saving gives it the
    /// password (and the notes), never a second login.
    var isUpdating: Bool { offer?.action == "update" || offer?.action == "same" }

    /// The name of the login saving updates (the offer's).
    var existingTitle: String? { isUpdating ? offer?.existingTitle : nil }

    /// A new login on a site the person said never to save logins for: nothing is written.
    var refused: Bool { offer?.action == "never" }

    /// A new login for a site: "Never ask on this site" is offered with it.
    var canNeverAsk: Bool { offer?.action == "add" && offer?.site != nil }

    /// A login for this site (and username, when one is typed) already has this very password.
    var unchanged: Bool { offer?.action == "same" }

    /// Nothing to write: the login already has this password and there is no note to add to it, by an offer about what the
    /// form holds now (not typed over a moment ago). The button closes the sheet.
    var closes: Bool {
        unchanged
            && notes.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && offered == [address, username.trimmingCharacters(in: .whitespaces), password]
    }

    /// The username field is empty: the person may type it.
    var noUsername: Bool { username.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    /// The site as the notice names it: the never-save list's entry, else the address's host.
    var site: String {
        if refused, let site = offer?.site { return site }
        let host = KeycoveCore.hostOf(url: address)
        return host.isEmpty ? address : host
    }

    /// A login is a password to keep: without one the core saves nothing.
    var canSave: Bool { !busy && !password.isEmpty && !refused }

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
        ready = true
        phase = .form
        Task {
            // A never-save list from before it moved into the vault goes there first, so the offer counts it.
            await Task.detached(priority: .userInitiated) { Shared.moveNeverSaveIntoVault() }.value
            await ask()
            if title.trimmingCharacters(in: .whitespaces).isEmpty, !address.isEmpty {
                // A new login's name, when the page gave none: the core's (the name its site's other logins are grouped
                // under, else the site's name).
                if let offered = offer, offered.action == "add", !offered.title.isEmpty {
                    title = offered.title
                } else {
                    title = KeycoveCore.siteName(url: address)
                }
            }
        }
    }

    /// The address, username or password changed: asks the core again in a moment (a burst of keys asks once).
    func refreshOffer() {
        guard ready else { return }
        asking?.cancel()
        asking = Task {
            try? await Task.sleep(nanoseconds: 250_000_000)
            guard !Task.isCancelled else { return }
            await ask()
        }
    }

    /// Asks the core, off the main thread, what saving what the form holds now would do.
    private func ask() async {
        let (page, user, secret) = (address, username.trimmingCharacters(in: .whitespaces), password)
        let next = await Task.detached(priority: .userInitiated) {
            SaveLogin.offer(address: page, username: user, password: secret)
        }.value
        // Typed on meanwhile: the newer question's answer is the one to show.
        guard page == address, user == username.trimmingCharacters(in: .whitespaces), secret == password else { return }
        offer = next
        offered = [page, user, secret]
    }

    func generate() {
        // The generator's options as the person last set them (the tools' generator, the editor's), this profile's.
        Shared.moveGeneratorOptions()
        let options = KeycoveCore.generatorOptions()
        do {
            password = try KeycoveCore.generatePasswordWith(options: options)
            generated = password
        } catch {
            self.error = describe(error)
        }
    }

    // MARK: Saving

    /// Saves by the core's rules, off the main thread: the login saved for this site and username gets the new password
    /// (the old one goes to its history) with the notes after its own, nothing else of it changes; otherwise a new login,
    /// unless the site is on the never-save list. Text shared with no address makes a login with only a name.
    func save() {
        if closes, !busy {
            done()
            return
        }
        guard canSave else { return }
        busy = true
        error = nil
        let user = username.trimmingCharacters(in: .whitespaces)
        let (page, name, secret, note) = (address, title, password, notes)
        Task {
            do {
                let result = try await Task.detached(priority: .userInitiated) {
                    try SaveLogin.save(address: page, title: name, username: user, password: secret, notes: note)
                }.value
                guard let message = SaveLogin.message(result) else {
                    // Nothing was written (the site went on the never-save list meanwhile): the form, asked again, says so.
                    await ask()
                    busy = false
                    return
                }
                // A generated password was used: into the generator's history (synced with the vault; nothing while
                // the history is off).
                if let made = generated, made == secret {
                    await Task.detached(priority: .userInitiated) { _ = try? KeycoveCore.rememberGenerated(password: made) }.value
                }
                savedText = message
                phase = .saved
                try? await Task.sleep(nanoseconds: 900_000_000)
                done()
            } catch {
                self.error = describe(error)
                busy = false
            }
        }
    }

    /// "Never ask on this site", for a new login: the site goes on the vault's never-save list (every device's, once
    /// synced) and the sheet closes with nothing saved.
    func neverAsk() {
        guard !busy, canNeverAsk, let site = offer?.site else { return }
        busy = true
        error = nil
        Task {
            do {
                try await Task.detached(priority: .userInitiated) { try SaveLogin.neverAsk(site: site) }.value
                cancel()
            } catch {
                self.error = describe(error)
                busy = false
            }
        }
    }
}
