// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import KeycoveCore

@MainActor
final class EditorModel: ObservableObject {
    @Published var form: ItemInput?
    @Published var info: KindInfo?
    @Published private(set) var original: ItemInput?
    @Published var loadError: String?
    @Published var error: String?
    /// The field `error` refers to (`title`, `totp`, `card.expiry`, `field.<n>`…), or nil.
    @Published private(set) var problemKey: String?
    @Published var busy = false
    @Published var working = false
    @Published var autoTitle: String?

    let fieldKinds = KeycoveCore.fieldKinds()
    let platforms = KeycoveCore.platforms()
    let cardKindOptions = KeycoveCore.cardKinds()
    private(set) var knownTags: [String] = []

    var dirty: Bool {
        guard let form, let original else { return false }
        return Self.tidied(form) != Self.tidied(original)
    }

    /// Normalized as saving would (core rule), to compare forms.
    private static func tidied(_ input: ItemInput) -> ItemInput {
        (try? KeycoveCore.tidyItem(input: input)) ?? input
    }

    /// `tag` and `favorite` are part of the initial state, so leaving untouched asks nothing.
    func load(
        id: String?, kind: String?, site: String? = nil, tag: String? = nil, favorite: Bool = false, session: Session
    ) async {
        guard form == nil else { return }
        // Includes ancestors (`Work` for `Work/Servers`) so a parent can be picked.
        knownTags = ((try? KeycoveCore.tagTree()) ?? []).map(\.path)
        do {
            let start = try await session.work { () -> ItemInput in
                var made: ItemInput
                if let id {
                    made = try KeycoveCore.itemFull(id: id).input
                } else if let site {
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

    /// Returns the saved id, or nil with `error` and `problemKey` set by the core's validation.
    /// Also gives an icon-less login its site's icon (core-side, no network).
    func save(session: Session) async -> String? {
        guard let toSave = form else { return nil }
        error = nil
        problemKey = nil
        busy = true
        // Off the main thread: checking an SSH key's passphrase derives a key.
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

    /// `kind`: `ed25519` or `post_quantum`.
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
