import AuthenticationServices
import KeycoveCore

/// Tells the system which logins, passkeys (iOS 17) and one-time codes (iOS 18) Keycove can fill, so they are suggested above the keyboard
/// (`ASCredentialIdentityStore`). Only the site, the username and a passkey's public ids go there, never a password, a key
/// or a code; the extension asks for Face ID before it fills.
///
/// Call `refresh(items:)` whenever the session's item list changes (`Session.reload`) and `clear()` when the vault is removed
/// from the phone.
@MainActor
enum AutofillIdentities {
    private static var pending: Task<Void, Never>?

    /// Replaces the identities by the logins with autofill on, the passkeys and (iOS 18) the one-time codes. Debounced: a
    /// burst of changes writes once.
    ///
    /// A locked vault reloads as an empty list: that must not wipe what is stored, so it is ignored. The identities stay
    /// until the next unlocked change (or `clear()`).
    static func refresh(items: [Item]) {
        guard KeycoveCore.isUnlocked() else { return }
        pending?.cancel()
        let logins = items.filter { $0.kind == "login" && $0.autofill && !$0.trashed && !$0.urls.isEmpty }
        let codes = items.filter { ($0.kind == "login" || $0.kind == "authenticator") && $0.hasTotp && !$0.trashed && !$0.urls.isEmpty }
        // Read now, while the vault is open (it may lock before the write below).
        let passkeys = (try? KeycoveCore.passkeysFor(rpId: nil)) ?? []
        pending = Task {
            try? await Task.sleep(nanoseconds: 1_500_000_000)
            guard !Task.isCancelled else { return }
            let store = ASCredentialIdentityStore.shared
            let state = await store.state()
            guard state.isEnabled else { return }
            var passwords: [ASPasswordCredentialIdentity] = []
            var seen = Set<String>()
            for item in logins {
                for url in item.urls {
                    var domain = KeycoveCore.siteDomain(url: url)
                    if domain.isEmpty { domain = hostOf(url) }
                    guard !domain.isEmpty, seen.insert("\(item.id)|\(domain)").inserted else { continue }
                    passwords.append(ASPasswordCredentialIdentity(
                        serviceIdentifier: ASCredentialServiceIdentifier(identifier: domain, type: .domain),
                        user: item.subtitle,
                        recordIdentifier: item.id
                    ))
                }
            }
            // Before iOS 17 the store holds passwords only.
            guard #available(iOS 17.0, *) else {
                await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
                    store.replaceCredentialIdentities(with: passwords) { _, _ in done.resume() }
                }
                return
            }
            var identities: [ASCredentialIdentity] = passwords
            for passkey in passkeys {
                identities.append(ASPasskeyCredentialIdentity(
                    relyingPartyIdentifier: passkey.rpId,
                    userName: passkey.userName.isEmpty ? passkey.displayName : passkey.userName,
                    credentialID: passkey.credentialId,
                    userHandle: passkey.userHandle,
                    recordIdentifier: passkey.id
                ))
            }
            if #available(iOS 18.0, *) {
                var seenCodes = Set<String>()
                for item in codes {
                    for url in item.urls {
                        var domain = KeycoveCore.siteDomain(url: url)
                        if domain.isEmpty { domain = hostOf(url) }
                        guard !domain.isEmpty, seenCodes.insert("\(item.id)|\(domain)").inserted else { continue }
                        identities.append(ASOneTimeCodeCredentialIdentity(
                            serviceIdentifier: ASCredentialServiceIdentifier(identifier: domain, type: .domain),
                            label: item.subtitle.isEmpty ? item.title : "\(item.title) (\(item.subtitle))",
                            recordIdentifier: item.id
                        ))
                    }
                }
            }
            try? await store.replaceCredentialIdentities(identities)
        }
    }

    /// Removes every suggestion (the vault was removed from this phone).
    static func clear() {
        pending?.cancel()
        Task { _ = try? await ASCredentialIdentityStore.shared.removeAllCredentialIdentities() }
    }
}
