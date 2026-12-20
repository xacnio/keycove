import CoreSpotlight
import Foundation
import KeycoveCore
import UniformTypeIdentifiers

/// The items' names in the iPhone's Spotlight search, when the person turns it on (Settings → Security; off by default).
/// Only what a list row shows by name: the title and the site, never a username, note or password, and nothing from the
/// protected section, the trash or the archive. Choosing a result opens Keycove on that item (after unlocking).
enum SpotlightIndex {
    private static let domain = "dev.xacnio.keycove.items"
    private static let key = "spotlight_enabled"

    static var enabled: Bool {
        get { Shared.defaults.bool(forKey: key) }
        set {
            Shared.defaults.set(newValue, forKey: key)
            if !newValue { clear() }
        }
    }

    /// Writes the index again from the vault's list (called whenever the list is read).
    static func refresh(items: [Item]) {
        guard enabled, CSSearchableIndex.isIndexingAvailable() else { return }
        let entries = items.filter { !$0.trashed && !$0.archived && $0.kind != "authenticator" }.map { item -> CSSearchableItem in
            let attributes = CSSearchableItemAttributeSet(contentType: .content)
            attributes.title = item.title
            if let site = item.urls.first.map({ KeycoveCore.siteDomain(url: $0) }), !site.isEmpty {
                attributes.contentDescription = site
            }
            return CSSearchableItem(uniqueIdentifier: item.id, domainIdentifier: domain, attributeSet: attributes)
        }
        let index = CSSearchableIndex.default()
        index.deleteSearchableItems(withDomainIdentifiers: [domain]) { _ in
            index.indexSearchableItems(entries, completionHandler: nil)
        }
    }

    /// Takes every name out of Spotlight (turned off, or the vault removed from this iPhone).
    static func clear() {
        CSSearchableIndex.default().deleteSearchableItems(withDomainIdentifiers: [domain], completionHandler: nil)
    }

    /// The item a Spotlight result stands for.
    static func itemID(of activity: NSUserActivity) -> String? {
        activity.userInfo?[CSSearchableItemActivityIdentifier] as? String
    }
}
