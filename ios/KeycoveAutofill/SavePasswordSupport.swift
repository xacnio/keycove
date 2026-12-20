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
    /// What the page called the login; empty: the core names a new one (the site's name), once the vault is open.
    var title: String
    var username: String
    var password: String
    /// A web address (`https://example.com`); empty for a request that names no site.
    var website: String

    /// The site's host as every screen shows it (the core's `hostOf`: no `www.`, port or path); nil for no site.
    var host: String? { Self.host(of: website) }

    static func host(of website: String) -> String? {
        let host = KeycoveCore.hostOf(url: website.trimmingCharacters(in: .whitespaces))
        return host.isEmpty ? nil : host
    }

    /// `title` is whatever the page called the login, if anything; `identifier` is the site the request names (a domain or an address).
    static func make(title: String?, user: String, password: String, identifier: String, isDomain: Bool) -> SavePasswordDraft {
        let site = identifier.trimmingCharacters(in: .whitespaces)
        var website = site
        if isDomain, !site.isEmpty, !site.contains("://") { website = "https://" + site }
        let name = (title ?? "").trimmingCharacters(in: .whitespaces)
        return SavePasswordDraft(title: name, username: user, password: password, website: website)
    }
}

// The vault side of a save is `SaveLogin` (Shared/SaveLogin.swift), the Share sheet's too: the core's rules, the same on
// every app. A login for the site with the same username (trimmed, any case) gets the new password; a new login is offered
// unless its site is on the vault's never-save list; a request with no site at all makes a login with only a name. (The
// app's AutoFill list of logins follows the vault the next time the app opens it: `AutofillIdentities` runs there, not in
// this process.)

// MARK: - The sheet

/// The form behind the sheet: the draft, editable, and the save. The vault is asked off the main thread.
@MainActor
final class SaveModel: ObservableObject {
    @Published var title: String
    @Published var username: String
    @Published var password: String
    @Published var website: String
    @Published var error: String?
    @Published private(set) var busy = false
    /// What the core offers for what the form holds now; nil until the vault is open.
    @Published private(set) var offer: SaveOffer?

    private var ready = false
    /// The website, username and password `offer` answers.
    private var offered: [String] = []
    /// The question about the form as it is now, while the person types (a burst of keys asks once).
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

    /// A login for this site with this username exists: saving updates its password.
    var updates: Bool { offer?.action == "update" }

    /// The vault already holds this very password for this login: nothing to write.
    var unchanged: Bool { offer?.action == "same" }

    /// A new login on a site the person said never to save logins for: nothing is written.
    var refused: Bool { offer?.action == "never" }

    /// A new login for a site: "Never ask on this site" is offered with it.
    var canNeverAsk: Bool { offer?.action == "add" && offer?.site != nil }

    /// The username field is empty (none was caught, or it was cleared): the person may type it.
    var noUsername: Bool { username.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    /// The site the notice names: the never-save list's entry, else the address's host.
    var site: String {
        if refused, let site = offer?.site { return site }
        return SavePasswordDraft.host(of: website) ?? website
    }

    /// The vault is open: from now on ask the core what saving would do.
    func opened() {
        ready = true
        Task {
            // A never-save list from before it moved into the vault goes there first, so the offer counts it.
            await Task.detached(priority: .userInitiated) { Shared.moveNeverSaveIntoVault() }.value
            await ask()
            // A new login's name, when the page gave none: the core's (the site's name, as its other logins are grouped).
            if title.trimmingCharacters(in: .whitespaces).isEmpty, let first = offer, first.action == "add" {
                title = first.title
            }
        }
    }

    /// The form changed: asks again in a moment.
    func refreshMatch() {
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
        let (site, user, secret) = (website, username, password)
        let next = await Task.detached(priority: .userInitiated) {
            SaveLogin.offer(address: site, username: user, password: secret)
        }.value
        // Typed on meanwhile: the newer question's answer is the one to show.
        guard site == website, user == username, secret == password else { return }
        offer = next
        offered = [site, user, secret]
    }

    func dismiss() { cancel() }

    func save() async {
        guard !busy else { return }
        // The button says Close for these, when the offer is about what the form holds (not typed over a moment ago).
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
                // Nothing was written (the site went on the never-save list meanwhile): the form, asked again, says so.
                await ask()
            } else {
                done()
            }
        } catch {
            self.error = describe(error)
        }
        busy = false
    }

    /// "Never ask on this site": the site goes on the vault's never-save list (every device's, once synced) and the sheet
    /// closes with nothing saved.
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

/// Unlock first (the same screen as the fill sheet), then the form.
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
                    // No username, and a login for the page already has this password: nothing to save.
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
                    // Leaves this site out of save offers from now on (the vault's list, on every device); nothing is saved.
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
            // No username was caught: the cursor waits in its field (a moment after the sheet appears, or focus is lost).
            guard model.noUsername else { return }
            try? await Task.sleep(nanoseconds: 400_000_000)
            if model.noUsername { usernameFocused = true }
        }
    }

    /// The username, with a word under it while it is empty (unless there is nothing to save anyway).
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
                // One field whose dots come and go: swapping a secure field for a plain one lost the password on the
                // next key.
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

    /// A labelled input in the sheet's look.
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
        let noUsername = draft.username.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        Task { @MainActor in
            if noUsername {
                // No username was caught: the sheet lets the person type one. Unless a login for the page already has this
                // password, when there is nothing to save.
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
                // One call by the shared path, off the main thread: it writes nothing when the login already has this
                // password, or for a new login on a never-save site (or an empty password).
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
