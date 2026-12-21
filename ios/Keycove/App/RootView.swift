import SwiftUI

/// Setup, the lock screen or the open vault, by the session's state.
struct RootView: View {
    @EnvironmentObject private var session: Session
    @ObservedObject private var profiles = ProfileList.shared
    @ObservedObject private var onboarding = Onboarding.shared

    var body: some View {
        Group {
            if profiles.switching {
                // A moment while one profile's vault locks and the next one's opens.
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .keycoveScreen()
            } else {
                switch session.state {
                case .none: SetupFlow()
                case .locked: UnlockScreen()
                case .unlocked: VaultStack()
                }
            }
        }
        // Each profile's screens start fresh: a lock screen or setup keeps nothing (a typed field, a kept Secret Key) of the
        // last profile's.
        .id(profiles.active.id)
        .animation(.easeInOut(duration: 0.25), value: session.state)
        // The "get ready" screen, over the open vault only: after the first setup, or opened from Settings › General.
        // Closed only by its own buttons; a lock takes it away (`vaultLocked`).
        .fullScreenCover(
            isPresented: Binding(
                get: { onboarding.showing && session.state == .unlocked && !profiles.switching },
                set: { _ in }
            )
        ) {
            OnboardingScreen { onboarding.close() }
        }
        .onChangeCompat(of: session.state) { _, state in
            if state != .unlocked { onboarding.vaultLocked() }
        }
        // Logins another app (Passwords, another manager) hands over: read once the vault is open, then the import preview.
        .credentialExchange()
    }
}

/// The open vault. On a phone: the home screen and the screens pushed over it (Android's `Vault()` routes). On an iPad
/// (regular width): a split view, the home screen as the sidebar and the opened screen in the detail column. Before iOS 16
/// (no split view with a path) an iPad shows the phone's layout.
private struct VaultStack: View {
    @EnvironmentObject private var router: Router
    @EnvironmentObject private var session: Session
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
        // The vault just unlocked is an older copy than this phone last saw (the desktop's rollback warning).
        .alert(
            L("older_vault_title"),
            isPresented: Binding(get: { session.olderVault != nil }, set: { if !$0 { session.olderVault = nil } }),
            presenting: session.olderVault
        ) { _ in
            Button(L("older_vault_dismiss"), role: .cancel) { session.olderVault = nil }
        } message: { older in
            Text(L("older_vault_text") + "\n\n" + L("older_vault_counts", String(older.now), String(older.was)) + "\n\n" + L("older_vault_advice"))
        }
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
        case .newTagged(let kind, let tag):
            // Files picked from storage come in untagged; every other kind starts with the tag.
            if kind == "document" { NewFilesScreen() } else { ItemEditorScreen(id: nil, kind: kind, tag: tag) }
        case .newFavorite(let kind):
            // Files picked from storage come in as they are; every other kind starts as a favorite.
            if kind == "document" { NewFilesScreen() } else { ItemEditorScreen(id: nil, kind: kind, favorite: true) }
        case .newForSite(let site): ItemEditorScreen(id: nil, kind: "login", site: site)
        case .trash: TrashScreen()
        case .archive: ArchiveScreen()
        case .settings: SettingsScreen()
        case .settingsPage(let page): SettingsPageScreen(page: page)
        case .audit: AuditScreen()
        case .renewals: AuditScreen(showingRenewals: true)
        case .emails: EmailsScreen()
        case .section: SectionScreen()
        case .generator: GeneratorScreen()
        }
    }
}
