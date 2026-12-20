import SwiftUI

/// What the rows of an item's page share: which secrets are shown, copying, saving to a file.
@MainActor
final class DetailContext: ObservableObject {
    @Published var revealed: Set<String> = []
    /// Text or bytes waiting for the person to pick where they go.
    @Published var export: ItemExportRequest?

    func isRevealed(_ key: String) -> Bool { revealed.contains(key) }

    private var hideTask: Task<Void, Never>?

    /// A shown secret hides itself again after the set time (Settings → Security), counted from the last reveal.
    func toggle(_ key: String) {
        if revealed.contains(key) { revealed.remove(key) } else { revealed.insert(key) }
        hideTask?.cancel()
        guard !revealed.isEmpty else { return }
        let seconds = Session.revealSeconds
        hideTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(seconds) * 1_000_000_000)
            guard !Task.isCancelled else { return }
            self?.revealed.removeAll()
        }
    }

    /// The item the page shows: copying one of its values counts as using it.
    var itemId: String?

    /// Copies; only a `secret` value leaves the clipboard after a while (a row's `Field.secret`, a code, a password).
    func copy(_ value: String, secret: Bool) {
        Clipboard.copy(value, secret: secret)
        if let itemId { Session.shared.recordUse(itemId) }
    }

    func saveFile(name: String, text: String) {
        export = ItemExportRequest(name: name, data: Data(text.utf8))
    }

    func saveFile(name: String, data: Data) {
        export = ItemExportRequest(name: name, data: data)
    }
}
