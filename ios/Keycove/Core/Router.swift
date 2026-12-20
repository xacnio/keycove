import SwiftUI

/// Where the open vault can go. `category` is what Android calls `list:<category>`: `all`, `favorites`,
/// `recent`, `trash`-less, or an item kind key (`login`, `card`, …).
enum Route: Hashable {
    case category(String)
    /// One site's logins as a grid of cards.
    case site(String)
    case detail(String)
    /// An existing item.
    case edit(String)
    /// A new item of this kind.
    case new(String)
    /// A new item of this kind carrying this tag (added from the tag's list).
    case newTagged(kind: String, tag: String)
    /// A new item of this kind that starts as a favorite (added from Favorites).
    case newFavorite(String)
    /// A new login for this site, its name and address filled in.
    case newForSite(String)
    case trash
    /// The archived items: kept, but out of the lists.
    case archive
    case settings
    /// A page of the settings (`appearance`, `security`, `sync`, `about`, …).
    case settingsPage(String)
    case audit
    /// The security check showing only the renewal reminders (a renewal notification's tap).
    case renewals
    case emails
    case section
    case generator
}

/// The stack of screens above the home screen. System swipe-back pops.
///
/// Two layouts share it. On a phone (compact width) the home screen is the stack's root and every screen is pushed
/// on `path`. On an iPad (regular width) the home screen is the sidebar of a split view and the stack is the detail
/// column's: `root` is its first screen (nil shows the "select an item" placeholder) and `path` is what is pushed over
/// it. Opening something from the sidebar replaces the detail's root (`open`); screens inside the detail still push.
@MainActor
final class Router: ObservableObject {
    /// The app's one router, for a list's rows to navigate without watching it (a row that watches the router is drawn
    /// again on every push).
    private(set) static weak var shared: Router?

    init() {
        Router.shared = self
    }

    @Published var path: [Route] = []
    /// Regular width only: the detail column's first screen, nil for the placeholder.
    @Published private(set) var root: Route?
    /// Whether the split layout is showing; `RootView` sets it from the size class.
    @Published private(set) var regular = false

    /// The screen the person is on in the detail (regular) or at the top of the stack; nil on the phone's home screen.
    var current: Route? { path.last ?? (regular ? root : nil) }

    /// Called when the layout changes (rotation, Split View, Stage Manager): the same screens, arranged for the new layout.
    func setRegular(_ value: Bool) {
        guard value != regular else { return }
        if value {
            root = path.first
            path = Array(path.dropFirst())
        } else {
            path = (root.map { [$0] } ?? []) + path
            root = nil
        }
        regular = value
    }

    /// Navigation that starts from the home screen (a row, a tile, a toolbar entry): pushes on a phone, replaces the
    /// detail column's screen on an iPad.
    func open(_ route: Route) {
        if regular {
            root = route
            path = []
        } else {
            path.append(route)
        }
    }

    func push(_ route: Route) { path.append(route) }

    /// Phone only: the floating bar's tab at the root of the stack (home, the generator or the settings). The tabs
    /// swap in place, with no back button, and what is pushed goes over the tab's screen.
    @Published private(set) var tab: HomeNavTab = .vault
    /// Set by the floating bar's Search away from home; home opens its search field and clears it.
    @Published var pendingSearch = false

    /// One of the floating bar's own screens (the generator, the settings): the phone's root tab, an iPad's detail.
    func openTab(_ route: Route) {
        guard !regular else { return open(route) }
        path.removeAll()
        switch route {
        case .generator: tab = .generator
        case .settings: tab = .settings
        default: tab = .vault
        }
    }

    /// The floating bar's Search from a screen other than home: back to home with its search field up.
    func searchHome() {
        popToRoot()
        pendingSearch = true
    }

    /// Goes back; on an iPad, from the detail's first screen, back to the placeholder.
    func pop() {
        if !path.isEmpty {
            path.removeLast()
        } else if regular {
            root = nil
        }
    }

    func popToRoot() {
        path.removeAll()
        root = nil
        tab = .vault
    }

    /// Replaces the top screen (a saved editor gives way to the item's page, as the desktop selects it).
    func replaceTop(with route: Route) {
        if !path.isEmpty {
            path.removeLast()
            path.append(route)
        } else if regular, root != nil {
            root = route
        } else {
            path.append(route)
        }
    }
}
