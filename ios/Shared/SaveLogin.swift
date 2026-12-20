import Foundation
import KeycoveCore

/// Saving a login the person hands over, AutoFill's save sheet and the Share sheet alike: one path, by the core's capture
/// rules (the same on every app). The login saved for the site and username gets the new password; otherwise a new login,
/// unless the site is on the vault's never-save list; with no address at all, a login with only a name.
///
/// Every call reads or writes the vault (and saving may fetch the site's icon): call them off the main thread.
enum SaveLogin {
    /// The pages to ask the core about: the address in the form, or none (a login with only a name).
    static func pages(_ address: String) -> [String] {
        let text = address.trimmingCharacters(in: .whitespacesAndNewlines)
        return text.isEmpty ? [] : [text]
    }

    /// What saving would do: `add` (its `title` is the core's name for it; empty with no address), `update` or `same` (login
    /// `id`, called `existingTitle`), `never` (a new login on a never-save site, `site` names it) or `none`. Nil while the
    /// vault is locked.
    static func offer(address: String, username: String, password: String) -> SaveOffer? {
        try? KeycoveCore.saveOfferOn(
            pages: pages(address), packageName: nil, appName: nil, username: username, password: password
        )
    }

    /// Saves, and says what was done (`SaveResult.action`: `added`, `updated`, `unchanged`, `refused`). An empty `title`
    /// takes the core's name for a new login; with no address either, the core asks for one (the error "Enter a title.").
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

    /// What to tell the person after a save; nil for `refused` (nothing was written: the form, asked again, says why).
    static func message(_ result: SaveResult) -> String? {
        switch result.action {
        case "added": return L("ios_share_saved")
        case "updated": return L("ios_share_updated")
        case "unchanged": return L("ios_save_unchanged")
        default: return nil
        }
    }

    /// "Never ask on this site": new logins for `site` are no longer offered, on every device (the list is in the vault).
    static func neverAsk(site: String) throws {
        _ = try KeycoveCore.setNeverSaveSite(siteOrUrl: site, on: true)
    }
}
