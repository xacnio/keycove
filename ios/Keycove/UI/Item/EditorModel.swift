import SwiftUI
import KeycoveCore

/// What the editor holds while it is open: the form, what it was when it opened (to tell unsaved changes), the lists the
/// form offers, and the work behind the buttons (load, switch kind, save, generate a key).
@MainActor
final class EditorModel: ObservableObject {
    @Published var form: ItemInput?
    @Published var info: KindInfo?
    @Published private(set) var original: ItemInput?
    @Published var loadError: String?
    @Published var error: String?
    @Published var busy = false
    /// A key is being generated.
    @Published var working = false
    /// The title the card number filled in; it follows the number until it is typed over.
    @Published var autoTitle: String?

    let fieldKinds = KeycoveCore.fieldKinds()
    let platforms = KeycoveCore.platforms()
    let cardKindOptions = KeycoveCore.cardKinds()
    private(set) var knownTags: [String] = []

    var dirty: Bool {
        guard let form, let original else { return false }
        return form.tidy() != original.tidy()
    }

    func load(id: String?, kind: String?, site: String? = nil, session: Session) async {
        guard form == nil else { return }
        knownTags = (try? KeycoveCore.tags()) ?? []
        do {
            var start = try await session.work { () -> ItemInput in
                if let id { return try KeycoveCore.itemFull(id: id).input }
                return try KeycoveCore.newItem(kind: kind ?? "login")
            }.tidy()
            // Another account for a site: its name and the address its logins use.
            if id == nil, let site {
                let logins = session.all.filter { $0.site == site }
                start.title = HomeSiteEntry.name(of: site, logins: logins)
                start.urls = [logins.lazy.compactMap(\.urls.first).first ?? "https://" + site]
            }
            form = start
            original = start
            info = KeycoveCore.kindInfo(kind: start.kind)
        } catch {
            loadError = describe(error)
        }
    }

    func set(_ next: ItemInput) {
        form = next
        error = nil
    }

    /// Changes what a new item is, keeping what carries over.
    func switchKind(_ next: String) {
        guard let current = form, current.kind != next else { return }
        let clean = current.tidy() == original?.tidy()
        guard let fresh = (try? KeycoveCore.newItem(kind: next))?.tidy() else { return }
        let nextInfo = KeycoveCore.kindInfo(kind: next)
        var made = fresh
        made.title = current.title
        made.notes = current.notes
        made.customFields = current.customFields
        made.tags = current.tags
        made.username = nextInfo?.usesUsername == true ? current.username : ""
        made.password = nextInfo?.usesPassword == true ? current.password : ""
        made.urls = nextInfo?.usesUrls == true ? current.urls : []
        form = made
        info = nextInfo
        if clean { original = fresh }
        autoTitle = nil
        error = nil
    }

    /// Saves; returns the saved item's id, or nil with `error` set.
    func save(session: Session) async -> String? {
        guard let current = form else { return nil }
        var clean = current.tidy()
        clean.customFields = current.customFields.filter {
            !$0.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || !$0.value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        }
        for field in clean.customFields {
            let problem = field.value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                ? nil : KeycoveCore.checkFieldValue(kind: field.kind, value: field.value)
            if let problem {
                let name = field.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    ? (fieldKinds.first { $0.key == field.kind }?.label ?? "") : field.name
                var text = problem
                while text.hasSuffix(".") { text.removeLast() }
                error = L("itm_field_error", name, text)
                return nil
            }
        }
        busy = true
        error = nil
        let toSave = clean
        do {
            let saved = try await session.work { try KeycoveCore.saveItem(input: toSave) }
            session.reload()
            busy = false
            return saved
        } catch {
            self.error = describe(error)
            busy = false
            return nil
        }
    }

    /// Makes an SSH key pair into the form (`kind`: `ed25519` or `post_quantum`).
    func generateSshKey(kind: String, session: Session) async {
        guard let current = form else { return }
        working = true
        defer { working = false }
        let comment = current.title.trimmingCharacters(in: .whitespaces)
        let passphrase = current.password
        do {
            let made = try await session.work { try KeycoveCore.generateSshKey(kind: kind, comment: comment, passphrase: passphrase) }
            if let latest = form {
                form = latest.write("value.private_key", made.privateKey).write("value.public_key", made.info.publicKey)
            }
        } catch {
            Toaster.shared.show(describe(error))
        }
    }
}
