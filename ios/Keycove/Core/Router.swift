import SwiftUI

/// Where the open vault can go. `category` is what Android calls `list:<category>`: `all`, `favorites`,
/// `recent`, `trash`-less, or an item kind key (`login`, `card`, …).
enum Route: Hashable {
    case category(String)
    case detail(String)
    /// An existing item.
    case edit(String)
    /// A new item of this kind.
    case new(String)
    case trash
    case settings
    /// A page of the settings (`appearance`, `security`, `sync`, `about`, …).
    case settingsPage(String)
    case audit
    case emails
    case section
    case generator
}

/// The stack of screens above the home screen. System swipe-back pops.
@MainActor
final class Router: ObservableObject {
    @Published var path: [Route] = []

    func push(_ route: Route) { path.append(route) }

    func pop() {
        if !path.isEmpty { path.removeLast() }
    }

    func popToRoot() { path.removeAll() }

    /// Replaces the top screen (a saved editor gives way to the item's page, as the desktop selects it).
    func replaceTop(with route: Route) {
        if !path.isEmpty { path.removeLast() }
        path.append(route)
    }
}
