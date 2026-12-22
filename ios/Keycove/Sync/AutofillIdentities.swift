// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import AuthenticationServices
import UIKit
import KeycoveCore

/// Registers fillable logins, passkeys (iOS 17) and codes (iOS 18) with ASCredentialIdentityStore.
/// Only site, username and passkey public ids go there; the extension asks for Face ID before filling.
@MainActor
enum AutofillIdentities {
    private static var pending: Task<Void, Never>?
    /// What the store holds, once written since the start.
    private static var written: Set<AutofillIdentity>?

    /// Debounced, unless something is gone: iOS must stop suggesting it even if the app ends now.
    /// A locked vault makes the core throw; ignored so stored identities aren't wiped.
    static func refresh() {
        // Read now: the vault may lock before the write.
        guard let found = try? KeycoveCore.autofillIdentities() else { return }
        let wanted = Set(found)
        let onlyNew = written?.isSubset(of: wanted) ?? false
        pending?.cancel()
        let background = BackgroundTime(name: "keycove-autofill")
        pending = Task {
            defer { background.end() }
            if onlyNew { try? await Task.sleep(nanoseconds: 1_500_000_000) }
            guard !Task.isCancelled else { return }
            let store = ASCredentialIdentityStore.shared
            let state = await store.state()
            guard state.isEnabled, !Task.isCancelled else { return }
            written = nil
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
                if !Task.isCancelled { written = wanted }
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
            do {
                try await store.replaceCredentialIdentities(identities)
                if !Task.isCancelled { written = wanted }
            } catch {
                // Written again on the next change.
            }
        }
    }

    private static func passwordIdentity(site: String, user: String, record: String) -> ASPasswordCredentialIdentity {
        ASPasswordCredentialIdentity(
            serviceIdentifier: ASCredentialServiceIdentifier(identifier: site, type: .domain),
            user: user,
            recordIdentifier: record
        )
    }

    static func clear() {
        pending?.cancel()
        written = nil
        Task { _ = try? await ASCredentialIdentityStore.shared.removeAllCredentialIdentities() }
    }
}

/// Time to finish a write after the app left the screen. Ends once: when done, or when iOS runs out.
@MainActor
private final class BackgroundTime {
    private var id = UIBackgroundTaskIdentifier.invalid

    init(name: String) {
        id = UIApplication.shared.beginBackgroundTask(withName: name) { [weak self] in self?.end() }
    }

    func end() {
        guard id != .invalid else { return }
        UIApplication.shared.endBackgroundTask(id)
        id = .invalid
    }
}

/// AutoFill setup. iOS 18 asks in a system sheet (app only, never an extension); otherwise iOS 17 opens
/// Settings at the providers; before iOS 17 it opens Keycove's Settings page and the caller shows steps.
@MainActor
enum AutofillSetup {
    enum Outcome {
        case on
        case settingsOpened
        /// Keycove's Settings page opened: show the steps.
        case steps
    }

    static func turnOn() async -> Outcome {
        if #available(iOS 18.0, *) {
            let accepted = await ASSettingsHelper.requestToTurnOnCredentialProviderExtension()
            // A yes counts even if the store hasn't caught up.
            let enabled = await prefAutofillEnabled()
            if accepted || enabled {
                // Identities aren't written while AutoFill is off.
                AutofillIdentities.refresh()
                return .on
            }
        }
        if #available(iOS 17.0, *) {
            do {
                try await ASSettingsHelper.openCredentialProviderAppSettings()
                return .settingsOpened
            } catch {
            }
        }
        prefOpenAppSettings()
        return .steps
    }
}
