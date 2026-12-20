import AuthenticationServices
import KeycoveCore

/// Tells the system which logins, passkeys (iOS 17) and one-time codes (iOS 18) Keycove can fill, so they are suggested above the keyboard
/// (`ASCredentialIdentityStore`). Only the site, the username and a passkey's public ids go there, never a password, a key
/// or a code; the extension asks for Face ID before it fills.
///
/// Call `refresh()` whenever the session's item list changes (`Session.reload`) and `clear()` when the vault is removed
/// from the phone.
@MainActor
enum AutofillIdentities {
    private static var pending: Task<Void, Never>?

    /// Replaces the identities by what the library lists (`autofillIdentities`: never a trashed or archived item, nor one
    /// in a locked protected section; web addresses only, one per site and item). Debounced: a burst of changes writes once.
    ///
    /// A locked vault lists nothing (the library throws): that must not wipe what is stored, so it is ignored. The
    /// identities stay until the next unlocked change (or `clear()`).
    static func refresh() {
        // Read now, while the vault is open (it may lock before the write below).
        guard let found = try? KeycoveCore.autofillIdentities() else { return }
        pending?.cancel()
        pending = Task {
            try? await Task.sleep(nanoseconds: 1_500_000_000)
            guard !Task.isCancelled else { return }
            let store = ASCredentialIdentityStore.shared
            let state = await store.state()
            guard state.isEnabled else { return }
            // Before iOS 17 the store holds passwords only.
            guard #available(iOS 17.0, *) else {
                var passwords: [ASPasswordCredentialIdentity] = []
                for identity in found {
                    if case let .password(site, user, record) = identity {
                        passwords.append(AutofillIdentities.passwordIdentity(site: site, user: user, record: record))
                    }
                }
                await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
                    store.replaceCredentialIdentities(with: passwords) { _, _ in done.resume() }
                }
                return
            }
            var identities: [ASCredentialIdentity] = []
            for identity in found {
                switch identity {
                case let .password(site, user, record):
                    identities.append(AutofillIdentities.passwordIdentity(site: site, user: user, record: record))
                case let .passkey(rp, user, credentialId, userHandle, record):
                    identities.append(ASPasskeyCredentialIdentity(
                        relyingPartyIdentifier: rp,
                        userName: user,
                        credentialID: credentialId,
                        userHandle: userHandle,
                        recordIdentifier: record
                    ))
                case let .code(site, label, record):
                    if #available(iOS 18.0, *) {
                        identities.append(ASOneTimeCodeCredentialIdentity(
                            serviceIdentifier: ASCredentialServiceIdentifier(identifier: site, type: .domain),
                            label: label,
                            recordIdentifier: record
                        ))
                    }
                }
            }
            try? await store.replaceCredentialIdentities(identities)
        }
    }

    private static func passwordIdentity(site: String, user: String, record: String) -> ASPasswordCredentialIdentity {
        ASPasswordCredentialIdentity(
            serviceIdentifier: ASCredentialServiceIdentifier(identifier: site, type: .domain),
            user: user,
            recordIdentifier: record
        )
    }

    /// Removes every suggestion (the vault was removed from this phone).
    static func clear() {
        pending?.cancel()
        Task { _ = try? await ASCredentialIdentityStore.shared.removeAllCredentialIdentities() }
    }
}

/// "Set up" for AutoFill, the same from the first-run screen and the AutoFill settings page. iOS 18 asks in a system sheet
/// right here (the app only, never an extension); when that is declined or fails, iOS 17 opens the Settings app at the
/// AutoFill providers; before iOS 17 (or when that fails too) it opens Keycove's page there and the caller shows the steps.
@MainActor
enum AutofillSetup {
    enum Outcome {
        /// Keycove is now the (or an) AutoFill provider.
        case on
        /// The Settings app opened at the AutoFill providers.
        case settingsOpened
        /// Keycove's page in the Settings app opened: show the steps.
        case steps
    }

    static func turnOn() async -> Outcome {
        if #available(iOS 18.0, *) {
            let accepted = await ASSettingsHelper.requestToTurnOnCredentialProviderExtension()
            // Read back from the store; a yes counts even if the store has not caught up yet.
            let enabled = await prefAutofillEnabled()
            if accepted || enabled {
                // The identities were never written while AutoFill was off.
                AutofillIdentities.refresh()
                return .on
            }
        }
        if #available(iOS 17.0, *) {
            do {
                try await ASSettingsHelper.openCredentialProviderAppSettings()
                return .settingsOpened
            } catch {
                // Falls through to Keycove's page.
            }
        }
        prefOpenAppSettings()
        return .steps
    }
}
