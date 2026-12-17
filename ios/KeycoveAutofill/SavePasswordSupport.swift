#if KEYCOVE_SAVE_PASSWORD_API

import AuthenticationServices
import SwiftUI
import UIKit
import KeycoveCore

// Saving a password iOS hands to Keycove (iOS 26.2 and later: the person signed up, or changed a password, and chose Keycove).
//
// Everything in this file needs the Xcode 26.2 SDK, so it is compiled only when the build setting
// KEYCOVE_SAVE_PASSWORD_API_FLAG turns the KEYCOVE_SAVE_PASSWORD_API condition on (Config.xcconfig does it for those SDKs).
// The names of the system calls were taken from a third-party implementation, not from Apple's documentation: see ios/README.md.

/// The switch in the app's AutoFill settings ("Offer to save new passwords"). The system asks the extension anyway when the
/// extension says it can save; with the switch off the request is declined.
enum SavePasswordSupport {
    /// Written by the app (ios/Keycove/UI/Settings/SettingsPages.swift) into the App Group's defaults.
    static let defaultsKey = "autofill_save_enabled"

    static var isEnabled: Bool {
        Shared.defaults.object(forKey: defaultsKey) as? Bool ?? true
    }
}

/// What the system wants saved, as plain text.
struct SavePasswordDraft {
    var title: String
    var username: String
    var password: String
    /// A web address (`https://example.com`); empty for a request that names no site.
    var website: String

    /// The site's host, for finding the logins the vault already has for it.
    var host: String? { Self.host(of: website) }

    static func host(of website: String) -> String? {
        let text = website.trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty else { return nil }
        let host = URLComponents(string: text)?.host ?? URLComponents(string: "https://" + text)?.host
        guard let host, !host.isEmpty else { return nil }
        return host
    }

    /// `title` is whatever the page called the login, if anything; `identifier` is the site the request names (a domain or an address).
    static func make(title: String?, user: String, password: String, identifier: String, isDomain: Bool) -> SavePasswordDraft {
        let site = identifier.trimmingCharacters(in: .whitespaces)
        var website = site
        if isDomain, !site.isEmpty, !site.contains("://") { website = "https://" + site }
        var name = (title ?? "").trimmingCharacters(in: .whitespaces)
        if name.isEmpty, !website.isEmpty { name = KeycoveCore.siteName(url: website) }
        return SavePasswordDraft(title: name, username: user, password: password, website: website)
    }
}

/// The vault side of a save: look for a login with the same site and username, then write.
enum SavePasswordStore {
    struct Existing {
        var id: String
        var password: String
    }

    /// The login for this site with this username, if the vault has one (so the new password updates it instead of making a twin).
    static func existing(username: String, website: String) -> Existing? {
        guard let host = SavePasswordDraft.host(of: website) else { return nil }
        let wanted = username.trimmingCharacters(in: .whitespaces).lowercased()
        let candidates = (try? KeycoveCore.findLogins(webDomain: host, packageName: nil)) ?? []
        for item in candidates where item.kind == "login" && !item.trashed {
            guard let full = try? KeycoveCore.itemFull(id: item.id) else { continue }
            if full.input.username.trimmingCharacters(in: .whitespaces).lowercased() == wanted {
                return Existing(id: item.id, password: full.input.password)
            }
        }
        return nil
    }

    /// Adds a login, or sets the password of `id`. (The app's AutoFill list of logins follows the vault the next time the app opens
    /// it: `AutofillIdentities` runs there, not in this process.)
    static func save(title: String, username: String, password: String, website: String, updating id: String?) throws {
        if let id {
            var input = try KeycoveCore.itemFull(id: id).input
            input.password = password
            _ = try KeycoveCore.saveItem(input: input)
        } else {
            var input = try KeycoveCore.newItem(kind: "login")
            input.title = title
            input.username = username
            input.password = password
            if !website.isEmpty { input.urls = [website] }
            _ = try KeycoveCore.saveItem(input: input)
        }
    }
}

// MARK: - The sheet

/// The form behind the sheet: the draft, editable, and the save.
@MainActor
final class SaveModel: ObservableObject {
    @Published var title: String
    @Published var username: String
    @Published var password: String
    @Published var website: String
    @Published var error: String?
    @Published private(set) var busy = false
    @Published private(set) var existing: SavePasswordStore.Existing?

    private var ready = false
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

    /// The vault already holds this very password for this login: nothing to write.
    var unchanged: Bool { existing.map { $0.password == password } ?? false }

    /// The vault is open: from now on look for an existing login.
    func opened() {
        ready = true
        refreshMatch()
    }

    func refreshMatch() {
        guard ready else { return }
        existing = SavePasswordStore.existing(username: username, website: website)
    }

    func dismiss() { cancel() }

    func save() async {
        guard !busy else { return }
        if unchanged {
            done()
            return
        }
        busy = true
        error = nil
        let (name, user, secret, site, id) = (title, username, password, website, existing?.id)
        do {
            try await Task.detached(priority: .userInitiated) {
                try SavePasswordStore.save(title: name, username: user, password: secret, website: site, updating: id)
            }.value
            done()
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

/// Unlock first (the same screen as the fill sheet), then the form.
struct SaveRoot: View {
    @ObservedObject var unlock: AutofillModel
    @ObservedObject var form: SaveModel

    var body: some View {
        NavigationStack {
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
        .onChange(of: unlock.phase) { _, phase in
            if phase == .unlocked { form.opened() }
        }
    }
}

private struct SaveForm: View {
    @ObservedObject var model: SaveModel
    @State private var shown = false

    var body: some View {
        ScrollView {
            VStack(spacing: 14) {
                if model.existing != nil {
                    notice(L(model.unchanged ? "ios_save_same" : "ios_save_exists", SavePasswordDraft.host(of: model.website) ?? model.website))
                }
                field(L("ios_save_name"), text: $model.title)
                field(L("ios_save_username"), text: $model.username, content: .username, keyboard: .emailAddress)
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
            }
            .padding(20)
        }
        .onChange(of: model.username) { _, _ in model.refreshMatch() }
        .onChange(of: model.website) { _, _ in model.refreshMatch() }
        .onChange(of: model.password) { _, _ in model.refreshMatch() }
    }

    private var canSave: Bool { !model.password.isEmpty && !model.busy }

    private var buttonTitle: String {
        if model.unchanged { return L("close") }
        return L(model.existing == nil ? "ios_save_button" : "ios_save_update_button")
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
                Group {
                    if shown {
                        TextField("", text: $model.password)
                    } else {
                        SecureField("", text: $model.password)
                    }
                }
                .font(shown ? Font.system(.body, design: .monospaced) : Font.body)
                .foregroundStyle(SaveStyle.text)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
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
        VStack(alignment: .leading, spacing: 3) {
            Text(label).font(.caption).foregroundStyle(SaveStyle.mute)
            TextField("", text: text)
                .font(Font.body)
                .foregroundStyle(SaveStyle.text)
                .keyboardType(keyboard)
                .textContentType(content)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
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

    /// With the interface: unlock (Face ID / Touch ID or the master password), then the form, prefilled.
    @available(iOSApplicationExtension 26.2, *)
    func beginSavePassword(_ draft: SavePasswordDraft) {
        Shared.startVault()
        // The person turned the offer off in Keycove's settings (the system still asks, since the extension says it can save).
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

    /// Without the interface: only possible when this process's vault is already open (it normally is not, since the vault
    /// never stays open here), so the system is asked to show the interface instead.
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
        Task { @MainActor in
            do {
                let existing = SavePasswordStore.existing(username: draft.username, website: draft.website)
                if existing?.password != draft.password {
                    try await Task.detached(priority: .userInitiated) {
                        try SavePasswordStore.save(
                            title: draft.title,
                            username: draft.username,
                            password: draft.password,
                            website: draft.website,
                            updating: existing?.id
                        )
                    }.value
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
