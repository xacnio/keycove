import SwiftUI
import KeycoveCore

// What home and the category lists share: the kinds, the categories, and what a row can do. Which items a category,
// a search and a sort take, how many each place holds and in what order the kinds come are the library's
// (`listItems`, `homeCounts`), the same on every platform. (Android's `VaultHome.kt`, `home/Categories.kt`.)

/// The kinds, as the library names and draws them; read once.
enum HomeKinds {
    static let all: [KindInfo] = KeycoveCore.kinds()
    private static let byKey: [String: KindInfo] = Dictionary(all.map { ($0.kind, $0) }, uniquingKeysWith: { first, _ in first })
    static func of(_ kind: String) -> KindInfo? { byKey[kind] }
}

/// The desktop's icon names as SF Symbols (the shared `glyphSymbol` covers the kinds; these are the extras).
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

/// A technical kind's sidebar colour on the desktop: `hsl(hue, .75, .68)`.
func homeHueColor(_ hue: Float) -> Color {
    HSL(h: Double(hue) * 360, s: 0.75, l: 0.68).color
}

let homeFavoriteColor = Color(rgb: 0xF5C04A)
let homeGeneratorColor = Color(rgb: 0x5ED8F0)

/// What the home list shows, kept as the library's category key: `all`, `fav`, `otp` (everything with a one-time code, as the
/// desktop's Authenticator), `kind:<kind>`, `tag:<path>` (a tag and the tags under it: `tag:Work` takes in `Work/Servers`),
/// `archive`, `trash`. A key from elsewhere is made one of these by `KeycoveCore.normalizeCategory`.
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

    /// The colour a tag category's icon is drawn in (`TagTint`); nil for any other category, or a tag with none.
    static func tint(_ category: String) -> Color? {
        tagOf(category).flatMap { TagTint.of(path: $0) }
    }

    // The list order, remembered across launches.
    static let sortUsed = "used"
    static let sortChanged = "changed"
    static let sortName = "name"
    /// A list's own order, set by dragging its items (the library's `custom`, synced with the vault's settings). Only in a
    /// list that can have one (`KeycoveCore.listOrderable`: Favorites and a tag's list); never kept as `sort`.
    static let sortCustom = "custom"

    /// The sorts every list offers; an orderable list adds `sortCustom`.
    static let sorts = [sortUsed, sortChanged, sortName]
    static let orderableSorts = sorts + [sortCustom]

    /// The sorts a category's list offers.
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

/// The order a category's list opens in. A list that can have its own order (Favorites, a tag's: `listOrderable`): the
/// sort picked in it while the app runs (not kept), else "Custom order" when it has a saved order (`listOrder`, the
/// library's: only ids still in the list), else the lists' sort. Any other list: the lists' sort. (Main thread only.)
enum HomeListSort {
    /// The sorts picked in orderable lists, by lowercase category key (`fav`, `tag:<path>`).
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

/// A list's saved order changed (dragged here, or another device's came with a sync): the lists are read again.
@MainActor
final class HomeListOrders: ObservableObject {
    static let shared = HomeListOrders()
    @Published private(set) var revision = 0

    func changed() {
        revision += 1
    }
}

/// A category's items as the library lists them: searched (every word somewhere; case, accents and Turkish i's folded),
/// narrowed by the card filter, sorted. Empty while the vault is locked. One call for the whole list, never one per row.
func homeList(category: String, query: String = "", sort: String, cardFilter: String = "all", limit: Int? = nil) -> [Item] {
    let filter = ListFilter(category: category, query: query, sort: sort, cardFilter: cardFilter, limit: limit.map { UInt32($0) })
    return (try? KeycoveCore.listItems(filter: filter)) ?? []
}

/// What a category list shows, worked out once for what it depends on and kept: the list's view is drawn again for many
/// reasons (a push, the search bar, a sheet), and asking the library and grouping a large vault each time made it stutter.
@MainActor
final class HomeListMemo: ObservableObject {
    enum Layout: Equatable { case sites, cards, grid }

    struct Input: Equatable {
        /// The session's list the result was read for: not filtered here, but when it changes the vault did, and the
        /// library is asked again.
        var items: [Item]
        var category: String
        var filter: String
        var sort: String
        var cardFilter: HomeCardFilter
        var layout: Layout
        /// `sites`: the logins of a site with more than one in the list under one row (`HomeSiteGrouping`); off, every
        /// item on its own row.
        var groupSites = true
        /// `HomeListOrders.revision`: a list's saved order changes no item, but the `custom` sort lists by it.
        var orderRevision = 0
    }

    struct Output {
        /// Nothing in the category, before the search and the card filter.
        var categoryEmpty = true
        /// What the list shows, sorted.
        var shown: [Item] = []
        /// `sites`: the rows with each site's logins together.
        var entries: [HomeSiteEntry] = []
        /// `cards`: by bank (the library's grouping: names trimmed, any case, A–Z, the unnamed last).
        var groups: [KeycoveCore.CardGroup] = []
    }

    private var last: (input: Input, output: Output)?

    func output(_ input: Input) -> Output {
        // Comparing the item lists is quick when they are the same list, as they are unless the vault changed.
        if let last, last.input == input { return last.output }
        var output = Output()
        output.shown = homeList(category: input.category, query: input.filter, sort: input.sort, cardFilter: input.cardFilter.key)
        if input.filter.trimmingCharacters(in: .whitespaces).isEmpty && input.cardFilter == .all {
            output.categoryEmpty = output.shown.isEmpty
        } else {
            // Searching or filtering: whether the category holds anything at all, asked for one item only.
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

/// Whether the lists put the logins of one site under one row that opens in place ("Group accounts of the same site", on
/// by default): this device's choice, kept with the app's other list choices (not synced with the look).
enum HomeSiteGrouping {
    static let key = "list_group_sites"
}

/// Whether the category grid leaves out the kinds with no items ("Hide empty categories", on by default on phones): this
/// device's choice, not synced with the look. The kinds the person hid (`Look.hidesKind`) stay out either way.
enum HomeEmptyKinds {
    static let key = "home_hide_empty_kinds"

    /// Every category in the order the apps list them, empty or not (the everyday ones with `otp`, then the technical).
    static let order: (everyday: [String], technical: [String]) = {
        let order = KeycoveCore.categoryOrder()
        return (order.everyday, order.technical)
    }()
}

/// How many items each place of home holds, the kinds in use in the order every app lists them, the tags, and what was
/// used last: read from the library in one pass when the vault changes (the session's list is the sign), not once per tile
/// on every redraw. `items` is that list.
@MainActor
enum HomeOverview {
    private static var items: [Item] = []
    private static var counted = false
    private static var counts = HomeCounts(counts: [:], everyday: [], technical: [], locked: 0, tags: [])
    /// Each tag's count by its lowercase path.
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

    /// Read again on the next ask though the items are the same: something it holds besides them changed (a tag's icon).
    static func forget() {
        counted = false
    }

    static func count(_ category: String, in items: [Item]) -> Int {
        update(items)
        if let tag = HomeCategory.tagOf(category) { return tagCounts[tag.lowercased()] ?? 0 }
        return Int(counts.counts[category] ?? 0)
    }

    /// The tags in use as a tree, depth first, each counting the items under it too.
    static func tags(_ items: [Item]) -> [TagNode] {
        update(items)
        return counts.tags
    }

    /// The categories with items: the everyday ones (`otp` among them), then the technical kinds.
    static func groups(_ items: [Item]) -> (everyday: [String], technical: [String]) {
        update(items)
        return (counts.everyday, counts.technical)
    }

    /// The five items used last (an item never used counts from its last change), most recent first.
    static func recent(_ items: [Item]) -> [Item] {
        update(items)
        return recentItems
    }
}

/// Which cards the card list shows, as on the desktop; the library decides which cards each keeps.
enum HomeCardFilter: CaseIterable {
    case all, credit, debit, virtual

    /// The library's key (`ListFilter.cardFilter`).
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

/// The protected section as home sees it.
struct HomeSectionInfo: Equatable {
    var state: String
    var lockedCount: Int

    static let off = HomeSectionInfo(state: "off", lockedCount: 0)

    /// Read from the vault; `off` when it can't be read.
    static func read() -> HomeSectionInfo {
        guard let state = try? KeycoveCore.sectionState() else { return .off }
        return HomeSectionInfo(state: state, lockedCount: Int((try? KeycoveCore.lockedCount()) ?? 0))
    }
}

/// The protected section and the trash as home shows them; read again whenever the items change or home returns. One for
/// the app, read off the main thread: a list being pushed doesn't wait for the vault.
@MainActor
final class HomePlaces: ObservableObject {
    static let shared = HomePlaces()

    @Published private(set) var section = HomeSectionInfo.off
    @Published private(set) var trashCount = 0
    /// The items whose renewal reminder is `due` or `soon`, by id, for the rows' clock mark. Reading them opens the
    /// items' secrets (when the password last changed), so it is done here, off the main thread.
    @Published private(set) var renewals: [String: String] = [:]

    private var reading = false
    private var again = false
    private var watch: Any?

    private init() {
        // `$all` tells before the list changes; the vault itself has changed by then.
        watch = Session.shared.$all.sink { [weak self] _ in self?.refresh() }
    }

    /// The `due` and `soon` reminders by item id. Any thread.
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

/// What a list's rows do: star, trash with Undo, copy.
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

    /// Moves to the trash; true when it went (the list then shows its Undo bar).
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

    /// Into the archive or back out of it, with a word to say so.
    static func setArchived(_ item: Item, _ archived: Bool) {
        do {
            _ = try KeycoveCore.setItemsArchived(ids: [item.id], archived: archived)
            Session.shared.reload()
            Toaster.shared.show(L(archived ? "archived_toast" : "unarchived_toast"))
        } catch {
            Toaster.shared.show(describe(error))
        }
    }

    /// Adds a tag to these items (the library's `bulkApply`, synced as every change is) and says to how many it was added
    /// (one that had it already is not counted).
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

    /// Copies one of the item's secrets; using it counts as use, so it rises in "Recently used".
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
