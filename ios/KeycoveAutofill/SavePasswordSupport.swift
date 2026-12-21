// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

#if KEYCOVE_SAVE_PASSWORD_API

import AuthenticationServices
import SwiftUI
import UIKit
import KeycoveCore

// iOS 26.2+ password saving. Needs the Xcode 26.2 SDK: compiled only with KEYCOVE_SAVE_PASSWORD_API
// (Config.xcconfig sets KEYCOVE_SAVE_PASSWORD_API_FLAG). API names come from a third-party
// implementation, not Apple's docs: see ios/README.md.

/// The system asks whenever the extension says it can save; with this off the request is declined.
enum SavePasswordSupport {
    /// Written by the app (SettingsPages.swift) into App Group defaults.
    static let defaultsKey = "autofill_save_enabled"

    static var isEnabled: Bool {
        Shared.defaults.object(forKey: defaultsKey) as? Bool ?? true
    }
}

struct SavePasswordDraft {
    /// Empty: the core names a new login after the site once the vault is open.
    var title: String
    var username: String
    var password: String
    /// e.g. `https://example.com`; empty when no site is named.
    var website: String

    /// The core's hostOf (no www., port or path); nil for no site.
    var host: String? { Self.host(of: website) }

    static func host(of website: String) -> String? {
        let host = KeycoveCore.hostOf(url: website.trimmingCharacters(in: .whitespaces))
        return host.isEmpty ? nil : host
    }

    /// `identifier` is the site the request names (domain or address).
    static func make(title: String?, user: String, password: String, identifier: String, isDomain: Bool) -> SavePasswordDraft {
        let site = identifier.trimmingCharacters(in: .whitespaces)
        var website = site
        if isDomain, !site.isEmpty, !site.contains("://") { website = "https://" + site }
        let name = (title ?? "").trimmingCharacters(in: .whitespaces)
        return SavePasswordDraft(title: name, username: user, password: password, website: website)
    }
}

// Vault side: SaveLogin (Shared/SaveLogin.swift), shared with the Share sheet. The system's
// AutoFill identities update the next time the app opens (AutofillIdentities runs there).

// MARK: - The sheet

/// The vault is queried off the main thread.
@MainActor
final class SaveModel: ObservableObject {
    @Published var title: String
    @Published var username: String
    @Published var password: String
    @Published var website: String
    @Published var error: String?
    @Published private(set) var busy = false
    /// Nil until the vault is open.
    @Published private(set) var offer: SaveOffer?

    private var ready = false
    /// Website, username and password that `offer` answers.
    private var offered: [String] = []
    /// Debounced: a burst of keys asks once.
    private var asking: Task<Void, Never>?
    private let done: () -> Void
    private let cancel: () -> Void

    init(draft: SavePasswordDraft, done: @escaping () -> Void, cancel: @escaping () -> Void) {
        title = draft.title
        username = draft.username
        password = draft.password
        website = draft.website
        self.done = done
        self.cancel = cancel
    }

    var updates: Bool { offer?.action == "update" }

    var unchanged: Bool { offer?.action == "same" }

    /// New login on a never-save site.
    var refused: Bool { offer?.action == "never" }

    var canNeverAsk: Bool { offer?.action == "add" && offer?.site != nil }

    var noUsername: Bool { username.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    /// Never-save entry, else the address's host.
    var site: String {
        if refused, let site = offer?.site { return site }
        return SavePasswordDraft.host(of: website) ?? website
    }

    func opened() {
        ready = true
        Task {
            // Migrate a pre-vault never-save list first so the offer counts it.
            await Task.detached(priority: .userInitiated) { Shared.moveNeverSaveIntoVault() }.value
            await ask()
            // Use the core's name (the site's) when the page gave none.
            if title.trimmingCharacters(in: .whitespaces).isEmpty, let first = offer, first.action == "add" {
                title = first.title
            }
        }
    }

    func refreshMatch() {
        guard ready else { return }
        asking?.cancel()
        asking = Task {
            try? await Task.sleep(nanoseconds: 250_000_000)
            guard !Task.isCancelled else { return }
            await ask()
        }
    }

    private func ask() async {
        let (site, user, secret) = (website, username, password)
        let next = await Task.detached(priority: .userInitiated) {
            SaveLogin.offer(address: site, username: user, password: secret)
        }.value
        // Typed on meanwhile: only the newest answer counts.
        guard site == website, user == username, secret == password else { return }
        offer = next
        offered = [site, user, secret]
    }

    func dismiss() { cancel() }

    func save() async {
        guard !busy else { return }
        // Close only when the offer matches the current form, not one typed over.
        if offered == [website, username, password] {
            if unchanged {
                done()
                return
            }
            if refused {
                cancel()
                return
            }
        }
        busy = true
        error = nil
        let (name, user, secret, site) = (title, username, password, website)
        do {
            let result = try await Task.detached(priority: .userInitiated) {
                try SaveLogin.save(address: site, title: name, username: user, password: secret)
            }.value
            if result.action == "refused" {
                // Nothing written (site went on the never-save list meanwhile): re-ask to show it.
                await ask()
            } else {
                done()
            }
        } catch {
            self.error = describe(error)
        }
        busy = false
    }

    /// Adds the site to the vault's never-save list (synced) and closes without saving.
    func neverAsk() async {
        guard !busy, canNeverAsk, let site = offer?.site else { return }
        busy = true
        error = nil
        do {
            try await Task.detached(priority: .userInitiated) { try SaveLogin.neverAsk(site: site) }.value
            cancel()
        } catch {
            self.error = describe(error)
        }
        busy = false
    }
}

private enum SaveStyle {
    static let background = Color(red: 0.051, green: 0.051, blue: 0.078)
    static let field = Color(red: 0.106, green: 0.106, blue: 0.153)
    static let line = Color(red: 0.157, green: 0.157, blue: 0.220)
    static let text = Color(red: 0.941, green: 0.941, blue: 0.961)
    static let dim = Color(red: 0.675, green: 0.675, blue: 0.753)
    static let mute = Color(red: 0.467, green: 0.467, blue: 0.557)
    static let accent = Color(red: 0.447, green: 0.384, blue: 1.0)
    static let warn = Color(red: 0.961, green: 0.722, blue: 0.239)
    static let danger = Color(red: 0.949, green: 0.333, blue: 0.353)
}

struct SaveRoot: View {
    @ObservedObject var unlock: AutofillModel
    @ObservedObject var form: SaveModel

    var body: some View {
        StackNavigation {
            Group {
                switch unlock.phase {
                case .starting:
                    ProgressView().tint(SaveStyle.accent).frame(maxWidth: .infinity, maxHeight: .infinity)
                case .missing:
                    Message(text: L("ios_autofill_vault_missing"))
                case .locked:
                    AutofillLocked(model: unlock, heading: L("ios_save_unlock"))
                case .unlocked:
                    SaveForm(model: form)
                }
            }
            .background(SaveStyle.background.ignoresSafeArea())
            .navigationTitle(L("ios_save_title"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(L("cancel")) { form.dismiss() }
                }
            }
        }
        .preferredColorScheme(.dark)
        .tint(SaveStyle.accent)
        .task { await unlock.start() }
        .onChangeCompat(of: unlock.phase) { _, phase in
            if phase == .unlocked { form.opened() }
        }
    }
}

private struct SaveForm: View {
    @ObservedObject var model: SaveModel
    @State private var shown = false
    @FocusState private var usernameFocused: Bool

    var body: some View {
        ScrollView {
            VStack(spacing: 14) {
                if model.unchanged && model.noUsername {
                    // No username, and a login already has this password: nothing to save.
                    notice(L("ios_save_unchanged"))
                } else if model.updates || model.unchanged || model.refused {
                    notice(L(model.refused ? "ios_save_never" : (model.unchanged ? "ios_save_same" : "ios_save_exists"), model.site))
                }
                field(L("ios_save_name"), text: $model.title)
                usernameField
                passwordField
                field(L("ios_save_website"), text: $model.website, content: .URL, keyboard: .URL)

                if let error = model.error {
                    Text(error).font(.footnote).foregroundStyle(SaveStyle.danger).frame(maxWidth: .infinity, alignment: .leading)
                }

                Button {
                    Task { await model.save() }
                } label: {
                    ZStack {
                        if model.busy {
                            ProgressView().tint(.white)
                        } else {
                            Text(buttonTitle).font(.body.weight(.semibold))
                        }
                    }
                    .frame(maxWidth: .infinity, minHeight: 50)
                    .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(canSave ? SaveStyle.accent : SaveStyle.field))
                    .foregroundStyle(canSave ? Color.white : SaveStyle.mute)
                }
                .buttonStyle(.plain)
                .disabled(!canSave)

                if model.canNeverAsk {
                    Button {
                        Task { await model.neverAsk() }
                    } label: {
                        Text(L("never_save_here"))
                            .font(.callout)
                            .foregroundStyle(SaveStyle.dim)
                            .frame(maxWidth: .infinity, minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .disabled(model.busy)
                }
            }
            .padding(20)
        }
        .onChangeCompat(of: model.username) { _, _ in model.refreshMatch() }
        .onChangeCompat(of: model.website) { _, _ in model.refreshMatch() }
        .onChangeCompat(of: model.password) { _, _ in model.refreshMatch() }
        .task {
            // No username caught: focus its field shortly after the sheet appears.
            guard model.noUsername else { return }
            try? await Task.sleep(nanoseconds: 400_000_000)
            if model.noUsername { usernameFocused = true }
        }
    }

    private var usernameField: some View {
        VStack(alignment: .leading, spacing: 6) {
            fieldBox(L("ios_save_username")) {
                TextField("", text: $model.username)
                    .font(Font.body)
                    .foregroundStyle(SaveStyle.text)
                    .keyboardType(.emailAddress)
                    .textContentType(.username)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .focused($usernameFocused)
            }
            if model.noUsername && !model.unchanged {
                Text(L("save_username_missing"))
                    .font(.footnote)
                    .foregroundStyle(SaveStyle.dim)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 4)
            }
        }
    }

    private var canSave: Bool { !model.password.isEmpty && !model.busy }

    private var buttonTitle: String {
        if model.unchanged || model.refused { return L("close") }
        return L(model.updates ? "ios_save_update_button" : "ios_save_button")
    }

    private func notice(_ text: String) -> some View {
        Text(text)
            .font(.footnote)
            .foregroundStyle(SaveStyle.warn)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 14).padding(.vertical, 10)
            .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(SaveStyle.warn.opacity(0.10)))
            .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(SaveStyle.warn.opacity(0.35), lineWidth: 1))
    }

    private var passwordField: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(L("ios_save_password")).font(.caption).foregroundStyle(SaveStyle.mute)
            HStack(spacing: 8) {
                // One field toggling dots: swapping secure/plain fields lost the password on the next key.
                SecretTextField(
                    text: $model.password,
                    secure: !shown,
                    font: .scaled(nil, size: 17, monospaced: true),
                    textColor: UIColor(SaveStyle.text)
                )
                .frame(minHeight: 22)
                Button {
                    shown.toggle()
                } label: {
                    Image(systemName: shown ? "eye.slash" : "eye").foregroundStyle(SaveStyle.dim)
                }
                .accessibilityLabel(L(shown ? "hide" : "show"))
            }
        }
        .padding(.horizontal, 14).padding(.vertical, 10)
        .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(SaveStyle.field))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(SaveStyle.line, lineWidth: 1))
    }

    private func field(
        _ label: String,
        text: Binding<String>,
        content: UITextContentType? = nil,
        keyboard: UIKeyboardType = .default
    ) -> some View {
        fieldBox(label) {
            TextField("", text: text)
                .font(Font.body)
                .foregroundStyle(SaveStyle.text)
                .keyboardType(keyboard)
                .textContentType(content)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
        }
    }

    private func fieldBox<Input: View>(_ label: String, @ViewBuilder input: () -> Input) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(label).font(.caption).foregroundStyle(SaveStyle.mute)
            input()
        }
        .padding(.horizontal, 14).padding(.vertical, 10)
        .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(SaveStyle.field))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(SaveStyle.line, lineWidth: 1))
    }
}

// MARK: - The two entry points' work

extension CredentialProviderViewController {
    @available(iOSApplicationExtension 26.2, *)
    static func draft(from request: ASSavePasswordRequest) -> SavePasswordDraft {
        let identifier = request.serviceIdentifier
        return SavePasswordDraft.make(
            title: request.title,
            user: request.credential.user,
            password: request.credential.password,
            identifier: identifier.identifier,
            isDomain: identifier.type == .domain
        )
    }

    /// Unlock, then the prefilled form.
    @available(iOSApplicationExtension 26.2, *)
    func beginSavePassword(_ draft: SavePasswordDraft) {
        Shared.startVault()
        // Turned off in settings: the system still asks since the extension says it can save.
        guard SavePasswordSupport.isEnabled else {
            fail(.userCanceled)
            return
        }
        let unlock = AutofillModel(
            target: .list(domains: draft.host.map { [$0] } ?? []),
            pick: { _ in },
            cancel: { [weak self] in self?.fail(.userCanceled) }
        )
        let form = SaveModel(
            draft: draft,
            done: { [weak self] in self?.finishSavePassword() },
            cancel: { [weak self] in self?.fail(.userCanceled) }
        )
        host(AnyView(SaveRoot(unlock: unlock, form: form)))
    }

    /// Only possible with the vault already open here, which it normally isn't, so the UI is requested.
    @available(iOSApplicationExtension 26.2, *)
    func saveSilently(_ draft: SavePasswordDraft) {
        Shared.startVault()
        guard SavePasswordSupport.isEnabled else {
            fail(.userCanceled)
            return
        }
        guard KeycoveCore.isUnlocked() else {
            fail(.userInteractionRequired)
            return
        }
        let noUsername = draft.username.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        Task { @MainActor in
            if noUsername {
                // No username: the sheet lets the user type one, unless a login already has this password.
                let offer = await Task.detached(priority: .userInitiated) { () -> SaveOffer? in
                    SaveLogin.offer(address: draft.website, username: "", password: draft.password)
                }.value
                if offer?.action == "same" {
                    finishSavePassword()
                } else {
                    fail(.userInteractionRequired)
                }
                return
            }
            do {
                // Shared path, off main: writes nothing if the password is unchanged, the site is never-save,
                // or the password is empty.
                let result = try await Task.detached(priority: .userInitiated) { () throws -> SaveResult in
                    Shared.moveNeverSaveIntoVault()
                    return try SaveLogin.save(
                        address: draft.website,
                        title: draft.title,
                        username: draft.username,
                        password: draft.password
                    )
                }.value
                if result.action == "refused" {
                    fail(.userCanceled)
                    return
                }
                finishSavePassword()
            } catch {
                fail(.userInteractionRequired)
            }
        }
    }

    @available(iOSApplicationExtension 26.2, *)
    private func finishSavePassword() {
        extensionContext.completeSavePasswordRequest(completionHandler: nil)
        // The vault never stays open in this process.
        KeycoveCore.lock()
    }
}

#endif
