import AuthenticationServices
import SwiftUI
import KeycoveCore

/// What the AutoFill screen is for.
enum AutofillTarget {
    /// The person picks a login for these sites (`ASCredentialServiceIdentifier` hosts, or whole addresses when the system
    /// gives them; empty = any).
    case list(domains: [String])
    /// The system asks for one login by its record identifier (the item id): unlock, then fill it. Also a passkey sign-in,
    /// a passkey registration or a one-time code the system asked for by record: unlock, then `pick` does the work.
    case record(String)
    /// A passkey sign-in for `rpId` (`allowed`: the credential ids the site accepts; empty = any): the passkeys for it, then the
    /// logins for the sites, as for `list`.
    case passkeys(rpId: String, domains: [String], allowed: [Data])
    /// A one-time code field (iOS 18): the logins and authenticators with a code for these sites.
    case codes(domains: [String])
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
    /// The passkeys for the site, for a passkey sign-in.
    @Published private(set) var passkeys: [PasskeyEntry] = []

    let target: AutofillTarget
    /// What the unlock screen says, instead of "Unlock to fill <site>".
    let heading: String?
    /// The login chosen (its item id).
    private let pick: (String) -> Void
    /// The passkey chosen, for a passkey sign-in.
    private let pickPasskey: (PasskeyEntry) -> Void
    private let cancel: () -> Void

    init(
        target: AutofillTarget,
        heading: String? = nil,
        pick: @escaping (String) -> Void,
        pickPasskey: @escaping (PasskeyEntry) -> Void = { _ in },
        cancel: @escaping () -> Void
    ) {
        self.target = target
        self.heading = heading
        self.pick = pick
        self.pickPasskey = pickPasskey
        self.cancel = cancel
    }

    /// What the person sees as the place: the first site's host, or a general word.
    var place: String {
        switch target {
        case .list(let domains), .codes(let domains):
            if let first = domains.first {
                let host = KeycoveCore.hostOf(url: first)
                return host.isEmpty ? first : host
            }
        case .passkeys(let rpId, _, _):
            return rpId
        case .record:
            break
        }
        return L("ios_autofill_any_site")
    }

    var isCodes: Bool {
        if case .codes = target { return true }
        return false
    }

    var isRecord: Bool {
        if case .record = target { return true }
        return false
    }

    func dismiss() { cancel() }

    func choose(_ item: Item) { pick(item.id) }

    func choose(_ passkey: PasskeyEntry) { pickPasskey(passkey) }

    /// The logins to show: what matches the site, or what the search finds among all of them. The library searches as every
    /// list does (each word somewhere, accents and Turkish i's folded), in one call for the whole list.
    var shown: [Item] {
        let text = query.trimmingCharacters(in: .whitespaces)
        if text.isEmpty { return matches.isEmpty ? everything : matches }
        let kept = Set((try? KeycoveCore.filterItems(ids: everything.map(\.id), query: text)) ?? [])
        return everything.filter { kept.contains($0.id) }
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
        if AutofillGrace.resume() {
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
            AutofillGrace.start()
            opened()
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
            AutofillGrace.start()
            opened()
        } catch {
            self.error = describe(error)
        }
        busy = false
    }

    // MARK: The logins

    private func opened() {
        switch target {
        case .record(let id):
            phase = .unlocked
            pick(id)
        case .list(let domains):
            everything = Self.logins()
            matches = Self.logins(on: domains)
            phase = .unlocked
        case .passkeys(let rpId, let domains, let allowed):
            // The library keeps only the passkeys the site accepts (`allowed`; empty = any), newest use first.
            passkeys = (try? KeycoveCore.findPasskeys(rpId: rpId, allowed: allowed)) ?? []
            everything = Self.logins()
            matches = Self.logins(on: domains)
            phase = .unlocked
        case .codes(let domains):
            everything = (try? KeycoveCore.findOneTimeCodes(webDomain: nil, packageName: nil)) ?? []
            let pages = Self.pages(of: domains)
            matches = pages.isEmpty ? [] : (try? KeycoveCore.findOneTimeCodesOn(pages: pages, packageName: nil)) ?? []
            phase = .unlocked
        }
    }

    /// The logins for any of the sites, ranked together by the library (each fits by its closest site).
    private static func logins(on domains: [String]) -> [Item] {
        let pages = Self.pages(of: domains)
        guard !pages.isEmpty else { return [] }
        return (try? KeycoveCore.findLoginsOn(pages: pages, packageName: nil)) ?? []
    }

    /// The sites as the library reads an address (`scheme://host` or the bare host; nothing for text that is no site),
    /// each once.
    private static func pages(of domains: [String]) -> [String] {
        var pages: [String] = []
        for domain in domains {
            if let page = KeycoveCore.pageFromAddress(text: domain), !pages.contains(page) { pages.append(page) }
        }
        return pages
    }

    /// Every login (never the archived or trashed ones), A–Z.
    private static func logins() -> [Item] {
        let filter = ListFilter(category: "kind:login", query: "", sort: "name", cardFilter: "all", limit: nil)
        return (try? KeycoveCore.listItems(filter: filter)) ?? []
    }
}
