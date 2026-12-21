// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI

@MainActor
final class DetailContext: ObservableObject {
    @Published var revealed: Set<String> = []
    @Published var export: ItemExportRequest?

    func isRevealed(_ key: String) -> Bool { revealed.contains(key) }

    private var hideTask: Task<Void, Never>?

    /// Revealed secrets re-hide after the Settings → Security delay, counted from the last reveal.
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

    /// Copying a value counts as using this item.
    var itemId: String?

    /// Only `secret` values expire from the clipboard.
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
