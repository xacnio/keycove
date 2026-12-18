import SwiftUI

/// Setup, the lock screen or the open vault, by the session's state.
struct RootView: View {
    @EnvironmentObject private var session: Session

    var body: some View {
        Group {
            switch session.state {
            case .none: SetupFlow()
            case .locked: UnlockScreen()
            case .unlocked: VaultStack()
            }
        }
        .animation(.easeInOut(duration: 0.25), value: session.state)
    }
}

/// The open vault. On a phone: the home screen and the screens pushed over it (Android's `Vault()` routes). On an iPad
/// (regular width): a split view, the home screen as the sidebar and the opened screen in the detail column. Before iOS 16
/// (no split view with a path) an iPad shows the phone's layout.
private struct VaultStack: View {
    @EnvironmentObject private var router: Router
    @Environment(\.horizontalSizeClass) private var sizeClass

    private var regular: Bool {
        guard #available(iOS 16.0, *) else { return false }
        return sizeClass == .regular
    }

    var body: some View {
        Group {
            if #available(iOS 16.0, *) {
                if regular { SplitVault() } else { compact }
            } else {
                compact
            }
        }
        .onAppear { router.setRegular(regular) }
        .onChangeCompat(of: regular) { _, now in router.setRegular(now) }
        // Drive holds another vault than this phone's: sync waits for the person's choice.
        .vaultConflictSheet()
    }

    private var compact: some View {
        PathNavigation(path: $router.path) {
            tabRoot
        } destination: { route in
            RouteScreen(route: route)
        }
    }

    /// The phone's root: the floating bar's tab, swapped in place.
    @ViewBuilder private var tabRoot: some View {
        switch router.tab {
        case .generator: GeneratorScreen()
        case .settings: SettingsScreen()
        case .vault, .search: VaultHomeScreen()
        }
    }
}

/// The iPad's split view: the home screen as the sidebar, the detail column's own stack beside it.
@available(iOS 16.0, *)
private struct SplitVault: View {
    @EnvironmentObject private var router: Router
    @State private var columns = NavigationSplitViewVisibility.all

    var body: some View {
        NavigationSplitView(columnVisibility: $columns) {
            VaultHomeScreen()
                .environment(\.inSidebar, true)
                .overlay(alignment: .trailing) {
                    Rectangle().fill(Palette.line).frame(width: 1).ignoresSafeArea().allowsHitTesting(false)
                }
                .navigationSplitViewColumnWidth(min: 320, ideal: 380, max: 460)
        } detail: {
            NavigationStack(path: $router.path) {
                detailRoot
                    .navigationDestination(for: Route.self) { route in
                        RouteScreen(route: route)
                    }
            }
        }
        .navigationSplitViewStyle(.balanced)
    }

    /// The screen opened from the sidebar; a new one starts fresh (`id`), as if pushed.
    @ViewBuilder private var detailRoot: some View {
        if let root = router.root {
            RouteScreen(route: root).id(root)
        } else {
            DetailPlaceholder()
        }
    }
}

/// The screen of a route, in either layout.
private struct RouteScreen: View {
    let route: Route

    var body: some View {
        switch route {
        case .category(let category): CategoryListScreen(category: category)
        case .site(let site): SiteScreen(site: site)
        case .detail(let id): ItemDetailScreen(id: id)
        case .edit(let id): ItemEditorScreen(id: id, kind: nil)
        case .new(let kind):
            if kind == "document" { NewFilesScreen() } else { ItemEditorScreen(id: nil, kind: kind) }
        case .newForSite(let site): ItemEditorScreen(id: nil, kind: "login", site: site)
        case .trash: TrashScreen()
        case .settings: SettingsScreen()
        case .settingsPage(let page): SettingsPageScreen(page: page)
        case .audit: AuditScreen()
        case .emails: EmailsScreen()
        case .section: SectionScreen()
        case .generator: GeneratorScreen()
        }
    }
}
