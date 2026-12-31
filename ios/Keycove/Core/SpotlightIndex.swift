// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import CoreSpotlight
import Foundation
import KeycoveCore
import UniformTypeIdentifiers

/// Item names in Spotlight, opt-in. Only title and site; never usernames, notes or passwords,
/// and nothing from the protected section, trash or archive.
enum SpotlightIndex {
    private static let domain = "dev.xacnio.keycove.items"
    private static var key: String { Shared.scoped("spotlight_enabled") }

    static var enabled: Bool {
        get { Shared.defaults.bool(forKey: key) }
        set {
            Shared.defaults.set(newValue, forKey: key)
            if !newValue { clear() }
        }
    }

    static func refresh(items: [Item]) {
        guard enabled, CSSearchableIndex.isIndexingAvailable() else { return }
        // The section's kinds stay out while it is open too: the index outlives the lock.
        let sectioned = (try? KeycoveCore.sectionState()) != "off"
        let kept = sectioned ? Set(HomeKinds.all.filter(\.goesInSection).map(\.kind)) : []
        let entries = items.filter { !$0.trashed && !$0.archived && $0.kind != "authenticator" && !kept.contains($0.kind) }.map { item -> CSSearchableItem in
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

    static func clear() {
        CSSearchableIndex.default().deleteSearchableItems(withDomainIdentifiers: [domain], completionHandler: nil)
    }

    static func itemID(of activity: NSUserActivity) -> String? {
        activity.userInfo?[CSSearchableItemActivityIdentifier] as? String
    }
}
