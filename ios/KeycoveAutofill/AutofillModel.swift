import AuthenticationServices
import SwiftUI
import KeycoveCore

/// What the AutoFill screen is for.
enum AutofillTarget {
    /// The person picks a login for these sites (`ASCredentialServiceIdentifier` hosts; empty = any).
    case list(domains: [String])
    /// The system asks for one login by its record identifier (the item id): unlock, then fill it.
    case record(String)
}

/// The state behind the AutoFill sheet: unlock (Face ID / Touch ID, else the master password), then the logins for the site.
/// The extension is light on purpose (about 120 MB of memory): no backdrop, no pictures, nothing of the app's own UI.
@MainActor
final class AutofillModel: ObservableObject {
    enum Phase {
        case starting
        /// No vault on this iPhone yet.
        case missing
        case locked
        case unlocked
    }

    @Published private(set) var phase = Phase.starting
    @Published private(set) var busy = false
    @Published var error: String?
    @Published var password = ""
    @Published var secretKeyText = ""
    @Published var query = ""
    @Published private(set) var matches: [Item] = []
    @Published private(set) var everything: [Item] = []
    @Published private(set) var canUseBiometrics = false
    @Published private(set) var needsSecretKey = false

    let target: AutofillTarget
    /// The login chosen (its item id).
    private let pick: (String) -> Void
    private let cancel: () -> Void

    init(target: AutofillTarget, pick: @escaping (String) -> Void, cancel: @escaping () -> Void) {
        self.target = target
        self.pick = pick
        self.cancel = cancel
    }

    /// What the person sees as the place: the first site, or a general word.
    var place: String {
        if case .list(let domains) = target, let first = domains.first { return first }
        return L("ios_autofill_any_site")
    }

    var isRecord: Bool {
        if case .record = target { return true }
        return false
    }

    func dismiss() { cancel() }

    func choose(_ item: Item) { pick(item.id) }

    /// The logins to show: what matches the site, or what the search finds among all of them.
    var shown: [Item] {
        let text = query.trimmingCharacters(in: .whitespaces).lowercased()
        if text.isEmpty { return matches.isEmpty ? everything : matches }
        return everything.filter { item in
            item.title.lowercased().contains(text) || item.subtitle.lowercased().contains(text)
                || item.urls.contains { $0.lowercased().contains(text) }
        }
    }

    /// Matches were found for the site (otherwise the list is every login, under a hint).
    var hasMatches: Bool { !matches.isEmpty }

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
        case .unlocked: opened()
        case .fallback(let message):
            error = message
            canUseBiometrics = Biometric.canUnlock()
        }
        busy = false
    }

    func unlockWithPassword() async {
        guard !busy, !password.isEmpty else { return }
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
        let typed = Data(password.utf8)
        do {
            try await Task.detached(priority: .userInitiated) {
                try KeycoveCore.unlock(password: typed, secretKey: key)
            }.value
            if Keys.secretKey() == nil { Keys.saveSecretKey(key) }
            password = ""
            secretKeyText = ""
            opened()
        } catch {
            self.error = describe(error)
        }
        busy = false
    }

    // MARK: The logins

    private func opened() {
        everything = ((try? KeycoveCore.items()) ?? []).filter { $0.kind == "login" && !$0.trashed }
        switch target {
        case .record(let id):
            phase = .unlocked
            pick(id)
        case .list(let domains):
            var seen = Set<String>()
            var found: [Item] = []
            for domain in domains {
                for item in (try? KeycoveCore.findLogins(webDomain: domain, packageName: nil)) ?? [] where seen.insert(item.id).inserted {
                    found.append(item)
                }
            }
            matches = found
            phase = .unlocked
        }
    }
}
