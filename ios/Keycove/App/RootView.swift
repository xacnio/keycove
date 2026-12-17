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
/// (regular width): a split view, the home screen as the sidebar and the opened screen in the detail column.
private struct VaultStack: View {
    @EnvironmentObject private var router: Router
    @Environment(\.horizontalSizeClass) private var sizeClass
    @State private var columns = NavigationSplitViewVisibility.all

    private var regular: Bool { sizeClass == .regular }

    var body: some View {
        Group {
            if regular { split } else { compact }
        }
        .onAppear { router.setRegular(regular) }
        .onChange(of: regular) { _, now in router.setRegular(now) }
        // Drive holds another vault than this phone's: sync waits for the person's choice.
        .vaultConflictSheet()
    }

    private var compact: some View {
        NavigationStack(path: $router.path) {
            VaultHomeScreen()
                .navigationDestination(for: Route.self) { route in
                    destination(route)
                }
        }
    }

    private var split: some View {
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
                        destination(route)
                    }
            }
        }
        .navigationSplitViewStyle(.balanced)
    }

    /// The screen opened from the sidebar; a new one starts fresh (`id`), as if pushed.
    @ViewBuilder private var detailRoot: some View {
        if let root = router.root {
            destination(root).id(root)
        } else {
            DetailPlaceholder()
        }
    }

    @ViewBuilder
    private func destination(_ route: Route) -> some View {
        switch route {
        case .category(let category): CategoryListScreen(category: category)
        case .detail(let id): ItemDetailScreen(id: id)
        case .edit(let id): ItemEditorScreen(id: id, kind: nil)
        case .new(let kind):
            if kind == "document" { NewFilesScreen() } else { ItemEditorScreen(id: nil, kind: kind) }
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
