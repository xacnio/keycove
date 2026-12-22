// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI

/// `category` matches Android's `list:<category>`: all, favorites, recent or an item kind.
enum Route: Hashable {
    case category(String)
    case site(String)
    case detail(String)
    case edit(String)
    case new(String)
    case newTagged(kind: String, tag: String)
    case newFavorite(String)
    case newForSite(String)
    case trash
    case archive
    case settings
    case settingsPage(String)
    case audit
    /// Security check filtered to renewals (notification tap).
    case renewals
    case emails
    case section
    case generator
}

/// Navigation stack above home; system swipe-back pops.
/// Phone: everything is pushed on `path`. iPad: home is the sidebar, `root` is the detail's first
/// screen (nil = placeholder) and `path` is pushed over it.
@MainActor
final class Router: ObservableObject {
    /// Lets rows navigate without observing the router (observers redraw on every push).
    private(set) static weak var shared: Router?

    init() {
        Router.shared = self
    }

    @Published var path: [Route] = []
    @Published private(set) var root: Route?
    @Published private(set) var regular = false
    /// The open editor has changes: nothing from outside may replace it unasked.
    @Published var unsaved = false

    var current: Route? { path.last ?? (regular ? root : nil) }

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

    /// Pushes on a phone; replaces the detail root on an iPad.
    func open(_ route: Route) {
        if regular {
            root = route
            path = []
        } else {
            path.append(route)
        }
    }

    func push(_ route: Route) { path.append(route) }

    /// Phone only: the stack's root tab. Tabs swap in place without a back button.
    @Published private(set) var tab: HomeNavTab = .vault
    /// Home opens its search field and clears this.
    @Published var pendingSearch = false

    func openTab(_ route: Route) {
        guard !regular else { return open(route) }
        path.removeAll()
        switch route {
        case .generator: tab = .generator
        case .settings: tab = .settings
        default: tab = .vault
        }
    }

    func searchHome() {
        popToRoot()
        pendingSearch = true
    }

    /// On an iPad, from the detail's first screen, back to the placeholder.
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
