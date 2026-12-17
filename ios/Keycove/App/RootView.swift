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

/// The open vault: the home screen and the screens pushed over it. (Android's `Vault()` routes.)
private struct VaultStack: View {
    @EnvironmentObject private var router: Router

    var body: some View {
        NavigationStack(path: $router.path) {
            VaultHomeScreen()
                .navigationDestination(for: Route.self) { route in
                    destination(route)
                }
        }
        // Drive holds another vault than this phone's: sync waits for the person's choice.
        .vaultConflictSheet()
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
