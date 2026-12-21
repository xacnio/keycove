// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import KeycoveCore

enum HomeKinds {
    static let all: [KindInfo] = KeycoveCore.kinds()
    private static let byKey: [String: KindInfo] = Dictionary(all.map { ($0.kind, $0) }, uniquingKeysWith: { first, _ in first })
    static func of(_ kind: String) -> KindInfo? { byKey[kind] }
}

func homeGlyph(_ glyph: String) -> String {
    switch glyph {
    case "Otp": return "clock"
    case "Star": return "star"
    case "Grid": return "square.grid.2x2"
    case "Trash": return "trash"
    case "ShieldCheck": return "checkmark.shield"
    case "Sparkle": return "sparkles"
    case "Lock": return "lock"
    case "Tag": return "tag"
    default: return glyphSymbol(glyph)
    }
}

func homeKindSymbol(_ kind: String) -> String {
    homeGlyph(HomeKinds.of(kind)?.glyph ?? "Tag")
}

/// Desktop sidebar colour `hsl(hue, .75, .68)`.
func homeHueColor(_ hue: Float) -> Color {
    HSL(h: Double(hue) * 360, s: 0.75, l: 0.68).color
}

let homeFavoriteColor = Color(rgb: 0xF5C04A)
let homeGeneratorColor = Color(rgb: 0x5ED8F0)

/// Core category keys: all, fav, otp (anything with a code), kind:<kind>, tag:<path> (includes subtags),
/// archive, trash. `normalizeCategory` maps other keys.
enum HomeCategory {
    static let all = "all"
    static let favorites = "fav"
    static let codes = "otp"
    static let archive = "archive"
    static let trash = "trash"

    static func kind(_ kind: String) -> String { "kind:\(kind)" }
    static func tag(_ tag: String) -> String { "tag:\(tag)" }

    static func kindOf(_ category: String) -> String? {
        category.hasPrefix("kind:") ? String(category.dropFirst(5)) : nil
    }

    static func tagOf(_ category: String) -> String? {
        category.hasPrefix("tag:") ? String(category.dropFirst(4)) : nil
    }

    static func label(_ category: String) -> String {
        if category == favorites { return L("home_favorites") }
        if category == codes { return L("home_authenticator") }
        if category == archive { return L("archive") }
        if category == trash { return L("home_trash") }
        if let kind = kindOf(category) { return HomeKinds.of(kind)?.plural ?? kind }
        if let tag = tagOf(category) { return "#" + tag }
        return L("home_all_items")
    }

    static func symbol(_ category: String) -> String {
        if category == favorites { return homeGlyph("Star") }
        if category == codes { return homeGlyph("Clock") }
        if category == archive { return "archivebox" }
        if category == trash { return homeGlyph("Trash") }
        if let kind = kindOf(category) { return homeKindSymbol(kind) }
        if let tag = tagOf(category) { return tagIconSymbol(KeycoveCore.tagIcon(path: tag)) }
        return homeGlyph("Grid")
    }

    static func tint(_ category: String) -> Color? {
        tagOf(category).flatMap { TagTint.of(path: $0) }
    }

    static let sortUsed = "used"
    static let sortChanged = "changed"
    static let sortName = "name"
    /// Drag-set order (core `custom`, synced). Only in orderable lists; never stored as `sort`.
    static let sortCustom = "custom"

    static let sorts = [sortUsed, sortChanged, sortName]
    static let orderableSorts = sorts + [sortCustom]

    static func sortOptions(for category: String) -> [String] {
        KeycoveCore.listOrderable(category: category) ? orderableSorts : sorts
    }

    static var sort: String {
        get { Shared.defaults.string(forKey: "home_sort") ?? sortUsed }
        set { Shared.defaults.set(newValue, forKey: "home_sort") }
    }
}

func homeSortLabel(_ sort: String) -> String {
    switch sort {
    case HomeCategory.sortName: return L("home_sort_name")
    case HomeCategory.sortChanged: return L("home_sort_changed")
    case HomeCategory.sortCustom: return L("home_sort_custom")
    default: return L("home_sort_used")
    }
}

/// Orderable lists: the sort picked this run, else "Custom order" when saved, else the global sort.
/// Others use the global sort. Main thread only.
enum HomeListSort {
    private static var picked: [String: String] = [:]

    static func sort(for category: String) -> String {
        guard KeycoveCore.listOrderable(category: category) else { return HomeCategory.sort }
        if let sort = picked[category.lowercased()] { return sort }
        return KeycoveCore.listOrder(category: category) != nil ? HomeCategory.sortCustom : HomeCategory.sort
    }

    static func pick(_ sort: String, for category: String) {
        guard KeycoveCore.listOrderable(category: category) else { return }
        picked[category.lowercased()] = sort
    }
}

@MainActor
final class HomeListOrders: ObservableObject {
    static let shared = HomeListOrders()
    @Published private(set) var revision = 0

    func changed() {
        revision += 1
    }
}

/// Searches (every word; case, accents and Turkish i folded), filters and sorts in one core call.
func homeList(category: String, query: String = "", sort: String, cardFilter: String = "all", limit: Int? = nil) -> [Item] {
    let filter = ListFilter(category: category, query: query, sort: sort, cardFilter: cardFilter, limit: limit.map { UInt32($0) })
    return (try? KeycoveCore.listItems(filter: filter)) ?? []
}

/// Memoized per input: the view redraws often and recomputing on a large vault stuttered.
@MainActor
final class HomeListMemo: ObservableObject {
    enum Layout: Equatable { case sites, cards, grid }

    struct Input: Equatable {
        /// Not filtered here; a change means the vault changed.
        var items: [Item]
        var category: String
        var filter: String
        var sort: String
        var cardFilter: HomeCardFilter
        var layout: Layout
        var groupSites = true
        /// A saved order changes no item, but the `custom` sort uses it.
        var orderRevision = 0
    }

    struct Output {
        var categoryEmpty = true
        var shown: [Item] = []
        var entries: [HomeSiteEntry] = []
        var groups: [KeycoveCore.CardGroup] = []
    }

    private var last: (input: Input, output: Output)?

    func output(_ input: Input) -> Output {
        if let last, last.input == input { return last.output }
        var output = Output()
        output.shown = homeList(category: input.category, query: input.filter, sort: input.sort, cardFilter: input.cardFilter.key)
        if input.filter.trimmingCharacters(in: .whitespaces).isEmpty && input.cardFilter == .all {
            output.categoryEmpty = output.shown.isEmpty
        } else {
            output.categoryEmpty = homeList(category: input.category, sort: input.sort, limit: 1).isEmpty
        }
        switch input.layout {
        case .sites: output.entries = HomeSiteEntry.group(output.shown, bySite: input.groupSites)
        case .cards: output.groups = KeycoveCore.groupCards(items: output.shown)
        case .grid: break
        }
        last = (input, output)
        return output
    }
}

enum HomeSiteGrouping {
    static let key = "list_group_sites"
}

/// Kinds hidden in `Look.hidesKind` stay out regardless.
enum HomeEmptyKinds {
    static let key = "home_hide_empty_kinds"

    static let order: (everyday: [String], technical: [String]) = {
        let order = KeycoveCore.categoryOrder()
        return (order.everyday, order.technical)
    }()
}

/// Counts, kinds in use, tags and recents, read in one core pass when the vault changes, not per tile.
@MainActor
enum HomeOverview {
    private static var items: [Item] = []
    private static var counted = false
    private static var counts = HomeCounts(counts: [:], everyday: [], technical: [], locked: 0, tags: [])
    private static var tagCounts: [String: Int] = [:]
    private static var recentItems: [Item] = []

    private static func update(_ next: [Item]) {
        if counted && next == items { return }
        items = next
        counted = true
        counts = (try? KeycoveCore.homeCounts()) ?? HomeCounts(counts: [:], everyday: [], technical: [], locked: 0, tags: [])
        tagCounts = Dictionary(counts.tags.map { ($0.path.lowercased(), Int($0.count)) }, uniquingKeysWith: { first, _ in first })
        recentItems = homeList(category: HomeCategory.all, sort: HomeCategory.sortUsed, limit: 5)
    }

    /// Forces a re-read when something besides the items changed (a tag icon).
    static func forget() {
        counted = false
    }

    static func count(_ category: String, in items: [Item]) -> Int {
        update(items)
        if let tag = HomeCategory.tagOf(category) { return tagCounts[tag.lowercased()] ?? 0 }
        return Int(counts.counts[category] ?? 0)
    }

    static func tags(_ items: [Item]) -> [TagNode] {
        update(items)
        return counts.tags
    }

    static func groups(_ items: [Item]) -> (everyday: [String], technical: [String]) {
        update(items)
        return (counts.everyday, counts.technical)
    }

    /// Never-used items count from their last change.
    static func recent(_ items: [Item]) -> [Item] {
        update(items)
        return recentItems
    }
}

enum HomeCardFilter: CaseIterable {
    case all, credit, debit, virtual

    var key: String {
        switch self {
        case .all: return "all"
        case .credit: return "credit"
        case .debit: return "debit"
        case .virtual: return "virtual"
        }
    }

    var label: String {
        switch self {
        case .all: return L("home_card_all")
        case .credit: return L("home_card_credit")
        case .debit: return L("home_card_debit")
        case .virtual: return L("home_card_virtual")
        }
    }
}

struct HomeSectionInfo: Equatable {
    var state: String
    var lockedCount: Int

    static let off = HomeSectionInfo(state: "off", lockedCount: 0)

    static func read() -> HomeSectionInfo {
        guard let state = try? KeycoveCore.sectionState() else { return .off }
        return HomeSectionInfo(state: state, lockedCount: Int((try? KeycoveCore.lockedCount()) ?? 0))
    }
}

/// Read off the main thread whenever items change or home returns, so pushes don't wait on the vault.
@MainActor
final class HomePlaces: ObservableObject {
    static let shared = HomePlaces()

    @Published private(set) var section = HomeSectionInfo.off
    @Published private(set) var trashCount = 0
    /// Due or soon renewals by id, for the clock mark. Reads secrets, so off the main thread.
    @Published private(set) var renewals: [String: String] = [:]

    private var reading = false
    private var again = false
    private var watch: Any?

    private init() {
        // `$all` fires before the list changes, but the vault has changed by then.
        watch = Session.shared.$all.sink { [weak self] _ in self?.refresh() }
    }

    nonisolated static func renewalStates() -> [String: String] {
        var states: [String: String] = [:]
        for found in (try? KeycoveCore.renewals()) ?? [] where found.renewal.state != "later" {
            states[found.item.id] = found.renewal.state
        }
        return states
    }

    func refresh() {
        guard !reading else {
            again = true
            return
        }
        reading = true
        Task.detached(priority: .utility) {
            let section = HomeSectionInfo.read()
            let count = (try? KeycoveCore.trashedItems().count) ?? 0
            let renewals = HomePlaces.renewalStates()
            await MainActor.run {
                let places = HomePlaces.shared
                if section != places.section { places.section = section }
                if count != places.trashCount { places.trashCount = count }
                if renewals != places.renewals { places.renewals = renewals }
                places.reading = false
                if places.again {
                    places.again = false
                    places.refresh()
                }
            }
        }
    }
}

@MainActor
enum HomeActions {
    static func toggleFavorite(_ item: Item) {
        do {
            try KeycoveCore.setFavorite(id: item.id, favorite: !item.favorite)
            Session.shared.reload()
        } catch {
            Toaster.shared.show(describe(error))
        }
    }

    static func trash(_ item: Item) -> Bool {
        do {
            try KeycoveCore.trashItem(id: item.id)
            Session.shared.reload()
            return true
        } catch {
            Toaster.shared.show(describe(error))
            return false
        }
    }

    static func restore(id: String) {
        do {
            try KeycoveCore.restoreItem(id: id)
            Session.shared.reload()
        } catch {
            Toaster.shared.show(describe(error))
        }
    }

    static func setArchived(_ item: Item, _ archived: Bool) {
        do {
            _ = try KeycoveCore.setItemsArchived(ids: [item.id], archived: archived)
            Session.shared.reload()
            Toaster.shared.show(L(archived ? "archived_toast" : "unarchived_toast"))
        } catch {
            Toaster.shared.show(describe(error))
        }
    }

    static func addTag(_ tag: String, to ids: [String]) {
        guard !ids.isEmpty else { return }
        do {
            let changed = try KeycoveCore.bulkApply(ids: ids, action: "add_tag", tag: tag)
            Session.shared.reload()
            Toaster.shared.show(Lp("tag_pick_added", Int(changed)))
        } catch {
            Toaster.shared.show(describe(error))
        }
    }

    enum Copy { case username, password, code }

    /// Counts as use, so it rises in "Recently used".
    static func copy(_ what: Copy, of item: Item) {
        do {
            let credentials = try KeycoveCore.credentials(id: item.id, markUsed: true)
            let value: String
            let secret: Bool
            switch what {
            case .username:
                value = credentials.username
                secret = false
            case .password:
                value = credentials.password
                secret = true
            case .code:
                value = credentials.totp ?? ""
                secret = true
            }
            if value.isEmpty {
                Toaster.shared.show(L("home_nothing_to_copy"))
            } else {
                Clipboard.copy(value, secret: secret)
            }
            Session.shared.reload(quiet: true)
        } catch {
            Toaster.shared.show(describe(error))
        }
    }
}
