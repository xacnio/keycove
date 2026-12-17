import SwiftUI
import KeycoveCore

// What home and the category lists share: the kinds, the categories, searching, sorting, and what a
// row can do. (Android's `VaultHome.kt`, `home/Categories.kt`, `home/Tiles.kt`.)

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

/// What the home list shows, kept as a string: `all`, `fav`, `otp` (everything with a one-time code, as the desktop's
/// Authenticator), `kind:<kind>`, `tag:<tag>`.
enum HomeCategory {
    static let all = "all"
    static let favorites = "fav"
    static let codes = "otp"

    static func kind(_ kind: String) -> String { "kind:\(kind)" }
    static func tag(_ tag: String) -> String { "tag:\(tag)" }

    static func kindOf(_ category: String) -> String? {
        category.hasPrefix("kind:") ? String(category.dropFirst(5)) : nil
    }

    static func tagOf(_ category: String) -> String? {
        category.hasPrefix("tag:") ? String(category.dropFirst(4)) : nil
    }

    /// Accepts a route's category as the other screens write it: Android's strings, `favorites`, or a bare kind key.
    static func normalized(_ category: String) -> String {
        switch category {
        case "", "all": return all
        case "fav", "favorites": return favorites
        case "otp", "codes": return codes
        default:
            if category.hasPrefix("kind:") || category.hasPrefix("tag:") { return category }
            return HomeKinds.of(category) != nil ? kind(category) : all
        }
    }

    static func accepts(_ category: String, _ item: Item) -> Bool {
        if category == favorites { return item.favorite }
        if category == codes { return item.hasTotp }
        if let kind = kindOf(category) { return item.kind == kind }
        if let tag = tagOf(category) { return item.tags.contains { $0.caseInsensitiveCompare(tag) == .orderedSame } }
        return true
    }

    /// The desktop's sidebar order: logins, codes, passkeys, cards, identities, notes, …
    private static let everyday = ["login", codes, "passkey", "card", "identity", "note", "document", "other"]

    /// Kinds and codes that have items, in sidebar order: everyday first, then the technical ones.
    static func groups(_ items: [Item]) -> (everyday: [String], technical: [String]) {
        let present = Set(items.map(\.kind))
        let anyCodes = items.contains { $0.hasTotp }
        let first = HomeCategory.everyday
            .filter { $0 == codes ? anyCodes : (present.contains($0) && $0 != "authenticator") }
            .map { $0 == codes ? $0 : kind($0) }
        let technical = HomeKinds.all.filter { $0.technical && present.contains($0.kind) }.map { kind($0.kind) }
        return (first, technical)
    }

    /// Tags in use, sorted as the library sorts them (case-insensitive, first spelling kept).
    static func tags(_ items: [Item]) -> [String] {
        var seen: [String: String] = [:]
        for item in items {
            for tag in item.tags where seen[tag.lowercased()] == nil { seen[tag.lowercased()] = tag }
        }
        return seen.values.sorted { $0.lowercased() < $1.lowercased() }
    }

    static func label(_ category: String) -> String {
        if category == favorites { return L("home_favorites") }
        if category == codes { return L("home_authenticator") }
        if let kind = kindOf(category) { return HomeKinds.of(kind)?.plural ?? kind }
        if let tag = tagOf(category) { return "#" + tag }
        return L("home_all_items")
    }

    static func symbol(_ category: String) -> String {
        if category == favorites { return homeGlyph("Star") }
        if category == codes { return homeGlyph("Clock") }
        if let kind = kindOf(category) { return homeKindSymbol(kind) }
        if category.hasPrefix("tag:") { return homeGlyph("Tag") }
        return homeGlyph("Grid")
    }

    // The list order, remembered across launches.
    static let sortUsed = "used"
    static let sortChanged = "changed"
    static let sortName = "name"

    static var sort: String {
        get { Shared.defaults.string(forKey: "home_sort") ?? sortUsed }
        set { Shared.defaults.set(newValue, forKey: "home_sort") }
    }
}

func homeSortLabel(_ sort: String) -> String {
    switch sort {
    case HomeCategory.sortName: return L("home_sort_name")
    case HomeCategory.sortChanged: return L("home_sort_changed")
    default: return L("home_sort_used")
    }
}

func homeSorted(_ items: [Item], _ sort: String) -> [Item] {
    switch sort {
    case HomeCategory.sortName:
        return items.sorted { $0.title.lowercased() < $1.title.lowercased() }
    case HomeCategory.sortChanged:
        return items.sorted { $0.updatedAt > $1.updatedAt }
    default:
        return items.sorted { ($0.usedAt > 0 ? $0.usedAt : $0.updatedAt) > ($1.usedAt > 0 ? $1.usedAt : $1.updatedAt) }
    }
}

extension Item {
    /// Whether the item fits a search: title, subtitle, sites, apps and tags.
    func homeMatches(_ query: String) -> Bool {
        let words = query.lowercased().split(separator: " ").map(String.init).filter { !$0.isEmpty }
        if words.isEmpty { return true }
        var haystack = title.lowercased() + " " + subtitle.lowercased()
        for url in urls { haystack += " " + url.lowercased() }
        for package in packages { haystack += " " + package.lowercased() }
        for tag in tags { haystack += " " + tag.lowercased() }
        return words.allSatisfy { haystack.contains($0) }
    }

    /// The site's name for the row's second line: the host without `www.`.
    var homeHost: String {
        guard let first = urls.first else { return "" }
        var text = first.components(separatedBy: "://").last ?? first
        text = text.components(separatedBy: "/").first ?? text
        text = text.components(separatedBy: "?").first ?? text
        return text.hasPrefix("www.") ? String(text.dropFirst(4)) : text
    }
}

/// Which cards the card list shows, as on the desktop.
enum HomeCardFilter: CaseIterable {
    case all, credit, debit, virtual

    var label: String {
        switch self {
        case .all: return L("home_card_all")
        case .credit: return L("home_card_credit")
        case .debit: return L("home_card_debit")
        case .virtual: return L("home_card_virtual")
        }
    }

    func keeps(_ item: Item) -> Bool {
        guard let card = item.card else { return self == .all }
        switch self {
        case .all: return true
        case .credit: return card.kind == "credit" || card.kind == "charge"
        case .debit: return card.kind == "debit" || card.kind == "prepaid"
        case .virtual: return card.virtualCard == true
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

/// The protected section and the trash as home shows them; read again whenever items change or the screen returns.
@MainActor
final class HomePlaces: ObservableObject {
    @Published private(set) var section = HomeSectionInfo.off
    @Published private(set) var trashCount = 0

    func refresh() {
        let next = HomeSectionInfo.read()
        if next != section { section = next }
        let count = (try? KeycoveCore.trashedItems().count) ?? 0
        if count != trashCount { trashCount = count }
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
