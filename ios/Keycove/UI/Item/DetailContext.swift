import SwiftUI

/// What the rows of an item's page share: which secrets are shown, copying, saving to a file.
@MainActor
final class DetailContext: ObservableObject {
    @Published var revealed: Set<String> = []
    /// Text or bytes waiting for the person to pick where they go.
    @Published var export: ItemExportRequest?

    func isRevealed(_ key: String) -> Bool { revealed.contains(key) }

    func toggle(_ key: String) {
        if revealed.contains(key) { revealed.remove(key) } else { revealed.insert(key) }
    }

    func copy(_ value: String, secret: Bool) {
        Clipboard.copy(value, secret: secret)
    }

    func saveFile(name: String, text: String) {
        export = ItemExportRequest(name: name, data: Data(text.utf8))
    }

    func saveFile(name: String, data: Data) {
        export = ItemExportRequest(name: name, data: data)
    }
}
