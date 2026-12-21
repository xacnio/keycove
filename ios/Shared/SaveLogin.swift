// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation
import KeycoveCore

/// One save path for AutoFill's save sheet and the Share sheet, by the core's capture rules.
/// Every call touches the vault (and may fetch a site icon): call off the main thread.
enum SaveLogin {
    /// The form's address, or none for a name-only login.
    static func pages(_ address: String) -> [String] {
        let text = address.trimmingCharacters(in: .whitespacesAndNewlines)
        return text.isEmpty ? [] : [text]
    }

    /// add (title: the core's name), update/same (login id, existingTitle), never (site names it)
    /// or none. Nil while locked.
    static func offer(address: String, username: String, password: String) -> SaveOffer? {
        try? KeycoveCore.saveOfferOn(
            pages: pages(address), packageName: nil, appName: nil, username: username, password: password
        )
    }

    /// An empty title takes the core's name; with no address too, the core errors ("Enter a title.").
    static func save(address: String, title: String, username: String, password: String, notes: String? = nil) throws -> SaveResult {
        let name = title.trimmingCharacters(in: .whitespaces)
        let note = (notes ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        return try KeycoveCore.saveCapturedOn(
            pages: pages(address), packageName: nil, appName: nil,
            title: name.isEmpty ? nil : name,
            username: username, password: password,
            notes: note.isEmpty ? nil : note
        )
    }

    /// Nil for refused: the re-asked form says why.
    static func message(_ result: SaveResult) -> String? {
        switch result.action {
        case "added": return L("ios_share_saved")
        case "updated": return L("ios_share_updated")
        case "unchanged": return L("ios_save_unchanged")
        default: return nil
        }
    }

    /// Synced: the list lives in the vault.
    static func neverAsk(site: String) throws {
        _ = try KeycoveCore.setNeverSaveSite(siteOrUrl: site, on: true)
    }
}
