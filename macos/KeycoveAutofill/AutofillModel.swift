import AppKit
import AuthenticationServices

/// What the system asked the extension for.
enum AutofillRequest {
    /// A login for a field; `record`: the one the system suggested, filled without the list.
    case password(record: String?)
    /// A passkey sign-in for a site. `allowed`: the credential ids the site accepts (any, when empty);
    /// `credentialID`: the passkey the system suggested, used without the list.
    case passkey(rp: String, clientDataHash: Data, allowed: [Data], credentialID: Data?)
    /// A new passkey the site wants to register. `algorithms`: the COSE algorithms the site takes (any, when
    /// empty); `excluded`: the credential ids it already has for this account. Keycove refuses what it can't make.
    case register(rp: String, userName: String, displayName: String, userHandle: Data, clientDataHash: Data, algorithms: [Int], excluded: [Data])
    /// A one-time code for a field; `record`: the login the system suggested.
    case oneTimeCode(record: String?)
}

/// What goes back to the system.
enum AutofillOutcome {
    case password(ASPasswordCredential)
    case assertion(Assertion)
    case registration(Registration)
    case code(String)

    struct Assertion {
        let rp: String
        let userHandle: Data
        let credentialID: Data
        let authenticatorData: Data
        let signature: Data
        let clientDataHash: Data
    }

    struct Registration {
        let rp: String
        let credentialID: Data
        let attestationObject: Data
        let clientDataHash: Data
    }
}

/// One thing in the list: a login (filled with its password, or its code) or a passkey.
struct Entry: Identifiable, Hashable {
    enum Kind { case login, passkey }

    let id: String
    let kind: Kind
    let title: String
    let detail: String
}

/// What the sheet shows and does: asks Keycove whether it is open, unlocks it with the master password typed here,
/// lists what fits the request and hands the chosen one back.
@MainActor
final class AutofillModel: ObservableObject {
    enum Phase: Equatable {
        case connecting
        /// Keycove isn't running: offer to open it.
        case notRunning
        /// Keycove has no vault on this Mac yet.
        case setup
        /// `typed`: the password can be typed here (this Mac keeps the Secret Key); otherwise Keycove's window opens.
        case locked(typed: Bool)
        case list
        /// A site asks to save a new passkey: the person says yes here.
        case confirmPasskey
    }

    @Published var phase = Phase.connecting
    @Published var entries: [Entry] = []
    @Published var unlocking = false
    @Published var working = false
    @Published var problem: String?

    /// The page, as Keycove matches logins against it.
    let url: String
    let request: AutofillRequest
    private let bridge = Bridge()
    private let finish: (AutofillOutcome) -> Void
    let cancel: () -> Void

    init(url: String, request: AutofillRequest, finish: @escaping (AutofillOutcome) -> Void, cancel: @escaping () -> Void) {
        self.url = url
        self.request = request
        self.finish = finish
        self.cancel = cancel
    }

    var site: String {
        switch request {
        case .passkey(let rp, _, _, _), .register(let rp, _, _, _, _, _, _): return rp
        default: return URL(string: url)?.host ?? url
        }
    }

    /// The title over the sheet.
    var title: String {
        switch request {
        case .passkey: return L("mac_autofill_title_passkey")
        case .register: return L("mac_autofill_title_register")
        case .oneTimeCode: return L("mac_autofill_title_code")
        case .password: return L("mac_autofill_title")
        }
    }

    /// The account a new passkey is for.
    var registeringUser: String {
        if case .register(_, let userName, _, _, _, _, _) = request { return userName }
        return ""
    }

    /// Runs a request off the main thread.
    private func ask(_ request: [String: Any]) async throws -> [String: Any] {
        let bridge = bridge
        return try await Task.detached { try bridge.ask(request) }.value
    }

    func start() async {
        problem = nil
        do {
            let status = try await ask(["type": "status"])
            switch status["state"] as? String {
            case "unlocked": await opened()
            case "setup": phase = .setup
            default: phase = .locked(typed: status["password_unlock"] as? Bool ?? false)
            }
        } catch {
            phase = .notRunning
        }
    }

    private func opened() async {
        switch request {
        case .password(let record?):
            await fill(id: record)
        case .oneTimeCode(let record?):
            await code(id: record)
        case .passkey(let rp, let hash, _, let credentialID?):
            await assert(rp: rp, clientDataHash: hash, item: nil, credentialID: credentialID)
        case .register:
            phase = .confirmPasskey
        case .password, .oneTimeCode, .passkey:
            await load()
        }
    }

    /// The list for the request: logins, logins with codes, or the site's passkeys and then its logins.
    private func load() async {
        var found: [Entry] = []
        do {
            if case .passkey(let rp, _, let allowed, _) = request {
                // Keycove lists only the credentials the site accepts (any, when it named none).
                var message: [String: Any] = ["type": "passkey_list", "rp_id": rp]
                if !allowed.isEmpty { message["allowed"] = allowed.map { $0.base64EncodedString() } }
                let reply = try await ask(message)
                let items = reply["items"] as? [[String: Any]] ?? []
                for item in items {
                    guard let id = item["id"] as? String else { continue }
                    let user = item["user_name"] as? String ?? ""
                    found.append(Entry(id: id, kind: .passkey, title: user.isEmpty ? (item["title"] as? String ?? rp) : user, detail: rp))
                }
            }
            var kind = "list"
            if case .oneTimeCode = request { kind = "code_list" }
            let reply = try await ask(["type": kind, "url": url])
            let items = reply["items"] as? [[String: Any]] ?? []
            found += items.compactMap { item in
                guard let id = item["id"] as? String else { return nil }
                let title = item["title"] as? String ?? ""
                let host = item["host"] as? String ?? ""
                let username = item["username"] as? String ?? ""
                return Entry(id: id, kind: .login, title: title.isEmpty ? host : title, detail: username.isEmpty ? host : username)
            }
        } catch {
            show(error)
        }
        entries = found
        phase = .list
    }

    func unlock(password: String) async {
        guard !password.isEmpty, !unlocking else { return }
        unlocking = true
        problem = nil
        defer { unlocking = false }
        do {
            _ = try await ask(["type": "unlock_password", "password": password])
            await opened()
        } catch {
            show(error)
        }
    }

    /// Brings Keycove's window up to unlock there (Touch ID, or the Secret Key it still needs).
    func unlockInKeycove() async {
        _ = try? await ask(["type": "unlock"])
    }

    /// Starts Keycove (in the menu bar), then asks again.
    func openKeycove() async {
        // …/Keycove.app/Contents/PlugIns/KeycoveAutofill.appex → …/Keycove.app
        let app = Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.arguments = ["--background"]
        configuration.activates = false
        _ = try? await NSWorkspace.shared.openApplication(at: app, configuration: configuration)
        for _ in 0..<20 {
            try? await Task.sleep(nanoseconds: 250_000_000)
            if (try? await ask(["type": "status"])) != nil { break }
        }
        await start()
    }

    /// The person picked an entry.
    func choose(_ entry: Entry) async {
        switch (entry.kind, request) {
        case (.passkey, .passkey(let rp, let hash, _, _)):
            await assert(rp: rp, clientDataHash: hash, item: entry.id, credentialID: nil)
        case (_, .oneTimeCode):
            await code(id: entry.id)
        default:
            await fill(id: entry.id)
        }
    }

    func fill(id: String) async {
        do {
            let reply = try await ask(["type": "fill", "url": url, "item": id])
            finish(.password(ASPasswordCredential(user: reply["username"] as? String ?? "", password: reply["password"] as? String ?? "")))
        } catch {
            show(error)
        }
    }

    private func code(id: String) async {
        do {
            let reply = try await ask(["type": "totp", "url": url, "item": id])
            finish(.code(reply["code"] as? String ?? ""))
        } catch {
            show(error)
        }
    }

    private func assert(rp: String, clientDataHash: Data, item: String?, credentialID: Data?) async {
        var message: [String: Any] = ["type": "passkey_assert", "rp_id": rp, "client_data_hash": clientDataHash.base64EncodedString()]
        if let item { message["item"] = item }
        if let credentialID { message["credential_id"] = credentialID.base64EncodedString() }
        do {
            let reply = try await ask(message)
            let data = { (key: String) in Data(base64Encoded: reply[key] as? String ?? "") ?? Data() }
            finish(.assertion(.init(
                rp: rp,
                userHandle: data("user_handle"),
                credentialID: data("credential_id"),
                authenticatorData: data("authenticator_data"),
                signature: data("signature"),
                clientDataHash: clientDataHash
            )))
        } catch {
            show(error)
            if phase != .list { phase = .list }
        }
    }

    /// Makes the passkey the site asked for and keeps it in the vault.
    func savePasskey() async {
        guard case .register(let rp, let userName, let displayName, let userHandle, let hash, let algorithms, let excluded) = request,
              !working else { return }
        working = true
        problem = nil
        defer { working = false }
        do {
            var message: [String: Any] = [
                "type": "passkey_create",
                "rp_id": rp,
                "user_name": userName,
                "display_name": displayName,
                "user_handle": userHandle.base64EncodedString(),
                "client_data_hash": hash.base64EncodedString(),
            ]
            // Keycove refuses a site that takes no key it can make, or an account it already has a passkey for.
            if !algorithms.isEmpty { message["algorithms"] = algorithms }
            if !excluded.isEmpty { message["excluded"] = excluded.map { $0.base64EncodedString() } }
            let reply = try await ask(message)
            let data = { (key: String) in Data(base64Encoded: reply[key] as? String ?? "") ?? Data() }
            finish(.registration(.init(
                rp: rp,
                credentialID: data("credential_id"),
                attestationObject: data("attestation_object"),
                clientDataHash: hash
            )))
        } catch {
            show(error)
        }
    }

    /// What to say when the list is empty.
    var emptyText: String {
        switch request {
        case .oneTimeCode: return L("mac_autofill_no_codes", site)
        case .passkey: return L("mac_autofill_no_passkeys", site)
        default: return L("mac_autofill_none", site)
        }
    }

    private func show(_ error: Error) {
        switch error {
        case Bridge.Failure.keycove(let code, let message):
            problem = code == "locked" ? L("mac_autofill_locked_again") : message
        case Bridge.Failure.notRunning: phase = .notRunning
        default: problem = L("mac_autofill_broken")
        }
    }
}

/// A text of the extension's own table.
func L(_ key: String, _ arguments: CVarArg...) -> String {
    let format = Bundle.main.localizedString(forKey: key, value: nil, table: nil)
    return arguments.isEmpty ? format : String(format: format, arguments: arguments)
}
