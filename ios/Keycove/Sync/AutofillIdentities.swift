import AuthenticationServices
import KeycoveCore

/// Tells the system which logins Keycove can fill, so they are suggested above the keyboard (`ASCredentialIdentityStore`).
/// Only the site and the username go there, never a password; the extension asks for Face ID before it fills.
///
/// Call `refresh(items:)` whenever the session's item list changes (`Session.reload`) and `clear()` when the vault is removed
/// from the phone.
@MainActor
enum AutofillIdentities {
    private static var pending: Task<Void, Never>?

    /// Replaces the identities by the logins with autofill on. Debounced: a burst of changes writes once.
    ///
    /// A locked vault reloads as an empty list: that must not wipe what is stored, so it is ignored. The identities stay
    /// until the next unlocked change (or `clear()`).
    static func refresh(items: [Item]) {
        guard KeycoveCore.isUnlocked() else { return }
        pending?.cancel()
        let logins = items.filter { $0.kind == "login" && $0.autofill && !$0.trashed && !$0.urls.isEmpty }
        pending = Task {
            try? await Task.sleep(nanoseconds: 1_500_000_000)
            guard !Task.isCancelled else { return }
            let store = ASCredentialIdentityStore.shared
            let state = await store.state()
            guard state.isEnabled else { return }
            var identities: [ASCredentialIdentity] = []
            var seen = Set<String>()
            for item in logins {
                for url in item.urls {
                    var domain = KeycoveCore.siteDomain(url: url)
                    if domain.isEmpty { domain = hostOf(url) }
                    guard !domain.isEmpty, seen.insert("\(item.id)|\(domain)").inserted else { continue }
                    identities.append(ASPasswordCredentialIdentity(
                        serviceIdentifier: ASCredentialServiceIdentifier(identifier: domain, type: .domain),
                        user: item.subtitle,
                        recordIdentifier: item.id
                    ))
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
