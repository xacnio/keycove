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
    /// The field `error` is about (`title`, `totp`, `card.expiry`, `field.<n>`…), marked on the form; nil when the
    /// error is not one field's.
    @Published private(set) var problemKey: String?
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
        return Self.tidied(form) != Self.tidied(original)
    }

    /// What saving keeps of the form (the core's rule: addresses split, tags cleaned, a card number's digits, empty own
    /// fields dropped), to compare two forms.
    private static func tidied(_ input: ItemInput) -> ItemInput {
        (try? KeycoveCore.tidyItem(input: input)) ?? input
    }

    /// `tag`: a new item started from a tag's list carries it from the start (part of what it opened as, so leaving
    /// untouched asks nothing). `favorite`: a new item started from Favorites starts as one, the same way.
    func load(
        id: String?, kind: String?, site: String? = nil, tag: String? = nil, favorite: Bool = false, session: Session
    ) async {
        guard form == nil else { return }
        // Every tag in use with the levels above it (`Work` for `Work/Servers`), so a parent can be picked too.
        knownTags = ((try? KeycoveCore.tagTree()) ?? []).map(\.path)
        do {
            let start = try await session.work { () -> ItemInput in
                var made: ItemInput
                if let id {
                    made = try KeycoveCore.itemFull(id: id).input
                } else if let site {
                    // Another account for a site: its name and the address its logins use.
                    made = try KeycoveCore.newItemForSite(site: site)
                } else {
                    made = try KeycoveCore.newItem(kind: kind ?? "login")
                }
                if id == nil, let tag, !tag.isEmpty,
                   !made.tags.contains(where: { $0.caseInsensitiveCompare(tag) == .orderedSame }) {
                    made.tags.append(tag)
                }
                if id == nil, favorite { made.favorite = true }
                return try KeycoveCore.tidyItem(input: made)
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
        problemKey = nil
    }

    /// Changes what a new item is, keeping what carries over (the core decides what does).
    func switchKind(_ next: String) {
        guard let current = form, current.kind != next else { return }
        let clean = original.map { Self.tidied($0) == Self.tidied(current) } ?? false
        guard let made = try? KeycoveCore.switchItemKind(input: current, kind: next) else { return }
        form = made
        info = KeycoveCore.kindInfo(kind: made.kind)
        if clean { original = Self.tidied(made) }
        autoTitle = nil
        error = nil
    }

    /// Saves; returns the saved item's id, or nil with `error` set. The core checks the whole form (the person's own
    /// fields too) and fails with the words to show; the field it fails on is marked (`problemKey`). Saving also gives a
    /// login without an icon the one another login on its site has (the core does it, no network).
    func save(session: Session) async -> String? {
        guard let toSave = form else { return nil }
        error = nil
        problemKey = nil
        busy = true
        // Off the main thread: checking an SSH key's passphrase derives a key, which takes a moment.
        let problem = try? await session.work { () throws -> FormProblem? in
            try KeycoveCore.itemProblem(input: toSave)
        }
        if let problem {
            error = problem.message
            problemKey = problem.key
            busy = false
            return nil
        }
        do {
            let saved = try await session.work { () throws -> String in
                try KeycoveCore.saveItem(input: toSave)
            }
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
