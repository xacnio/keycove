// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import KeycoveCore

/// Share sheet state: unlock, then save the shared page as a login by the core's capture rules
/// (SaveLogin). Kept light like the AutoFill extension.
@MainActor
final class ShareModel: ObservableObject {
    enum Phase {
        case starting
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
    /// add, update (login id gets the password), same, never (never-save site), none (no password).
    /// Nil until the vault is open.
    @Published private(set) var offer: SaveOffer?
    @Published private(set) var savedText = ""

    private var content = SharedContent()
    /// If saved unchanged, it goes into the generator's history.
    private var generated: String?
    private var ready = false
    /// Address, trimmed username and password that `offer` answers.
    private var offered: [String] = []
    /// Debounced while typing.
    private var asking: Task<Void, Never>?
    private let done: () -> Void
    private let cancel: () -> Void

    init(done: @escaping () -> Void, cancel: @escaping () -> Void) {
        self.done = done
        self.cancel = cancel
    }

    func dismiss() { cancel() }

    /// Call before start().
    func prefill(_ shared: SharedContent) {
        content = shared
        website = shared.url
        notes = shared.text
        title = shared.title
    }

    private var address: String { website.trimmingCharacters(in: .whitespacesAndNewlines) }

    /// Same site and username (trimmed, any case) exists: saving updates it, never a second login.
    var isUpdating: Bool { offer?.action == "update" || offer?.action == "same" }

    var existingTitle: String? { isUpdating ? offer?.existingTitle : nil }

    /// New login on a never-save site.
    var refused: Bool { offer?.action == "never" }

    var canNeverAsk: Bool { offer?.action == "add" && offer?.site != nil }

    var unchanged: Bool { offer?.action == "same" }

    /// Nothing to write and the offer matches the current form: the button closes the sheet.
    var closes: Bool {
        unchanged
            && notes.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && offered == [address, username.trimmingCharacters(in: .whitespaces), password]
    }

    var noUsername: Bool { username.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    /// Never-save entry, else the address's host.
    var site: String {
        if refused, let site = offer?.site { return site }
        let host = KeycoveCore.hostOf(url: address)
        return host.isEmpty ? address : host
    }

    /// Without a password the core saves nothing.
    var canSave: Bool { !busy && !password.isEmpty && !refused }

    // MARK: Starting and unlocking

    func start() async {
        Shared.startVault()
        guard KeycoveCore.hasVault() else {
            phase = .missing
            return
        }
        needsSecretKey = Keys.secretKey() == nil && KeycoveCore.vaultNeedsSecretKey()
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
        // `nil` for a vault that opens with the password alone.
        let key: String?
        if !KeycoveCore.vaultNeedsSecretKey() {
            key = nil
        } else if let saved = Keys.secretKey() {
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
                if let key {
                    try KeycoveCore.unlock(password: typed, secretKey: key)
                } else {
                    try KeycoveCore.unlockPasswordOnly(password: typed)
                }
            }.value
            if let key, Keys.secretKey() == nil { Keys.saveSecretKey(key) }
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
            // Migrate a pre-vault never-save list first so the offer counts it.
            await Task.detached(priority: .userInitiated) { Shared.moveNeverSaveIntoVault() }.value
            await ask()
            if title.trimmingCharacters(in: .whitespaces).isEmpty, !address.isEmpty {
                // The core's name for a new login when the page gave none (its site's group, else the site).
                if let offered = offer, offered.action == "add", !offered.title.isEmpty {
                    title = offered.title
                } else {
                    title = KeycoveCore.siteName(url: address)
                }
            }
        }
    }

    /// Debounced: a burst of keys asks once.
    func refreshOffer() {
        guard ready else { return }
        asking?.cancel()
        asking = Task {
            try? await Task.sleep(nanoseconds: 250_000_000)
            guard !Task.isCancelled else { return }
            await ask()
        }
    }

    private func ask() async {
        let (page, user, secret) = (address, username.trimmingCharacters(in: .whitespaces), password)
        let next = await Task.detached(priority: .userInitiated) {
            SaveLogin.offer(address: page, username: user, password: secret)
        }.value
        // Typed on meanwhile: only the newest answer counts.
        guard page == address, user == username.trimmingCharacters(in: .whitespaces), secret == password else { return }
        offer = next
        offered = [page, user, secret]
    }

    func generate() {
        // Use this profile's generator options, migrating legacy ones first.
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

    /// Off main. A login for the site and username gets the new password (old one to history) and
    /// the notes appended; otherwise a new login unless never-save. No address: name-only login.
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
                    // Nothing written (site went on the never-save list meanwhile): re-ask to show it.
                    await ask()
                    busy = false
                    return
                }
                // A generated password was used: add it to the generator's history (no-op while off).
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

    /// Adds the site to the vault's never-save list (synced) and closes without saving.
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
