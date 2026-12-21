// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import AuthenticationServices
import SwiftUI
import KeycoveCore

enum AutofillTarget {
    /// ASCredentialServiceIdentifier hosts, or full URLs when given; empty = any.
    case list(domains: [String])
    /// By record identifier (item id). Also passkey sign-in/registration and codes requested by record.
    case record(String)
    /// `allowed`: credential ids the site accepts; empty = any. Passkeys first, then logins.
    case passkeys(rpId: String, domains: [String], allowed: [Data])
    /// iOS 18 one-time code field.
    case codes(domains: [String])
    /// iOS 18 "AutoFill › Passwords" in any text field: pick a login, then which value to insert.
    case insert
}

/// Values offered from the login picked for `.insert` when it holds more than one.
struct TextChoice {
    let id: String
    let title: String
    let options: [TextOption]
}

struct TextOption: Identifiable {
    enum Part: Hashable { case username, password, code }

    let part: Part
    let label: String
    /// Nil for the one-time code, read again on insert since it changes every ~30 s.
    let text: String?

    var id: Part { part }
}

/// Kept light on purpose (about 120 MB of memory): no backdrop, pictures or app UI.
@MainActor
final class AutofillModel: ObservableObject {
    enum Phase {
        case starting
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
    @Published private(set) var passkeys: [PasskeyEntry] = []
    @Published var textChoice: TextChoice?
    @Published var nothingToInsert = false

    let target: AutofillTarget
    /// Replaces "Unlock to fill <site>".
    let heading: String?
    private let pick: (String) -> Void
    private let pickPasskey: (PasskeyEntry) -> Void
    private let insert: (String) -> Void
    private let cancel: () -> Void

    init(
        target: AutofillTarget,
        heading: String? = nil,
        pick: @escaping (String) -> Void,
        pickPasskey: @escaping (PasskeyEntry) -> Void = { _ in },
        insert: @escaping (String) -> Void = { _ in },
        cancel: @escaping () -> Void
    ) {
        self.target = target
        self.heading = heading
        self.pick = pick
        self.pickPasskey = pickPasskey
        self.insert = insert
        self.cancel = cancel
    }

    /// The first site's host, or a general word.
    var place: String {
        switch target {
        case .list(let domains), .codes(let domains):
            if let first = domains.first {
                let host = KeycoveCore.hostOf(url: first)
                return host.isEmpty ? first : host
            }
        case .passkeys(let rpId, _, _):
            return rpId
        case .record, .insert:
            break
        }
        return L("ios_autofill_any_site")
    }

    var title: String {
        if isCodes { return L("otp_fill_title") }
        if isInsert { return L("ios_insert_title") }
        return L("fill_with_keycove")
    }

    var emptyText: String {
        if isCodes { return L("otp_none", place) }
        if isInsert { return L("ios_insert_no_logins") }
        return L("ios_autofill_no_logins", place)
    }

    var isCodes: Bool {
        if case .codes = target { return true }
        return false
    }

    var isRecord: Bool {
        if case .record = target { return true }
        return false
    }

    var isInsert: Bool {
        if case .insert = target { return true }
        return false
    }

    func dismiss() { cancel() }

    func choose(_ item: Item) {
        if isInsert {
            offerText(item)
        } else {
            pick(item.id)
        }
    }

    func choose(_ passkey: PasskeyEntry) { pickPasskey(passkey) }

    /// Site matches, or search results over all logins (one library call for the whole list).
    var shown: [Item] {
        let text = query.trimmingCharacters(in: .whitespaces)
        if text.isEmpty { return matches.isEmpty ? everything : matches }
        let kept = Set((try? KeycoveCore.filterItems(ids: everything.map(\.id), query: text)) ?? [])
        return everything.filter { kept.contains($0.id) }
    }

    /// Otherwise the list is every login, under a hint.
    var hasMatches: Bool { !matches.isEmpty }

    // MARK: Text for any field

    /// Secrets are read now, for this login only. A single option goes in at once.
    private func offerText(_ item: Item) {
        guard let found = try? KeycoveCore.credentials(id: item.id, markUsed: true) else {
            nothingToInsert = true
            return
        }
        var options: [TextOption] = []
        if !found.username.isEmpty {
            options.append(TextOption(part: .username, label: L("ios_insert_username", found.username), text: found.username))
        }
        if !found.password.isEmpty {
            options.append(TextOption(part: .password, label: L("ios_insert_password"), text: found.password))
        }
        if found.totp != nil {
            options.append(TextOption(part: .code, label: L("ios_insert_code"), text: nil))
        }
        switch options.count {
        case 0: nothingToInsert = true
        case 1: put(options[0], from: item.id)
        default: textChoice = TextChoice(id: item.id, title: item.title, options: options)
        }
    }

    /// The code is read fresh; username and password as read at pick time.
    func put(_ option: TextOption, from id: String) {
        textChoice = nil
        if let text = option.text {
            insert(text)
        } else if let code = try? KeycoveCore.fillOneTimeCode(id: id) {
            insert(code)
        } else {
            nothingToInsert = true
        }
    }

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
            // The library filters by `allowed` (empty = any), newest use first.
            passkeys = (try? KeycoveCore.findPasskeys(rpId: rpId, allowed: allowed)) ?? []
            everything = Self.logins()
            matches = Self.logins(on: domains)
            phase = .unlocked
        case .codes(let domains):
            everything = (try? KeycoveCore.findOneTimeCodes(webDomain: nil, packageName: nil)) ?? []
            let pages = Self.pages(of: domains)
            matches = pages.isEmpty ? [] : (try? KeycoveCore.findOneTimeCodesOn(pages: pages, packageName: nil)) ?? []
            phase = .unlocked
        case .insert:
            // Any text field: no site, so every login A–Z.
            everything = Self.logins()
            phase = .unlocked
        }
    }

    /// Ranked together; each login fits by its closest site.
    private static func logins(on domains: [String]) -> [Item] {
        let pages = Self.pages(of: domains)
        guard !pages.isEmpty else { return [] }
        return (try? KeycoveCore.findLoginsOn(pages: pages, packageName: nil)) ?? []
    }

    /// scheme://host or bare host; non-sites dropped; deduplicated.
    private static func pages(of domains: [String]) -> [String] {
        var pages: [String] = []
        for domain in domains {
            if let page = KeycoveCore.pageFromAddress(text: domain), !pages.contains(page) { pages.append(page) }
        }
        return pages
    }

    /// Excludes archived and trashed; A–Z.
    private static func logins() -> [Item] {
        let filter = ListFilter(category: "kind:login", query: "", sort: "name", cardFilter: "all", limit: nil)
        return (try? KeycoveCore.listItems(filter: filter)) ?? []
    }
}
