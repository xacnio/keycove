// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI

struct RootView: View {
    @EnvironmentObject private var session: Session
    @ObservedObject private var profiles = ProfileList.shared
    @ObservedObject private var onboarding = Onboarding.shared

    var body: some View {
        Group {
            if profiles.switching {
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
        // Fresh screens per profile: nothing typed carries over.
        .id(profiles.active.id)
        .animation(.easeInOut(duration: 0.25), value: session.state)
        // "Get ready" screen over the open vault; closes only via its buttons or a lock.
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
        .credentialExchange()
    }
}

/// iPad uses a split view; iOS 15 has no path-based one, so it gets the phone layout.
private struct VaultStack: View {
    @EnvironmentObject private var router: Router
    @EnvironmentObject private var session: Session
    @ObservedObject private var onboarding = Onboarding.shared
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
        .vaultConflictSheet()
        .alert(L("biometric_ask_title"), isPresented: Binding(
            get: { session.askingBiometric && session.olderVault == nil },
            set: { if !$0 { session.askingBiometric = false } }
        )) {
            Button(L("biometric_ask_yes")) { Biometric.enabled = true }
            Button(L("biometric_ask_no"), role: .cancel) { Biometric.enabled = false }
        } message: {
            Text(L("biometric_ask_text"))
        }
        // A first copy has nothing to be compared with: its age is shown instead.
        .alert(L("ios_restored_title"), isPresented: Binding(
            get: { session.restoredNewest != nil && !session.askingBiometric && session.olderVault == nil && !onboarding.showing },
            set: { if !$0 { session.restoredNewest = nil } }
        )) {
            Button(L("close"), role: .cancel) {}
        } message: {
            Text(L("restore_newest_change", (session.restoredNewest ?? Date()).formatted(date: .long, time: .shortened)))
        }
        // The unlocked vault is older than the last one seen here (rollback warning), or was changed
        // outside Keycove (both counts 0).
        .alert(
            L(session.olderVault.map { $0.was == 0 && $0.now == 0 } == true ? "changed_vault_title" : "older_vault_title"),
            isPresented: Binding(get: { session.olderVault != nil }, set: { if !$0 { session.olderVault = nil } }),
            presenting: session.olderVault
        ) { _ in
            Button(L("older_vault_dismiss"), role: .cancel) { session.olderVault = nil }
        } message: { older in
            if older.was == 0 && older.now == 0 {
                Text(L("changed_vault_text") + "\n\n" + L("older_vault_advice"))
            } else {
                Text(L("older_vault_text") + "\n\n" + L("older_vault_counts", String(older.now), String(older.was)) + "\n\n" + L("older_vault_advice"))
            }
        }
    }

    private var compact: some View {
        PathNavigation(path: $router.path) {
            tabRoot
        } destination: { route in
            RouteScreen(route: route)
        }
    }

    @ViewBuilder private var tabRoot: some View {
        switch router.tab {
        case .generator: GeneratorScreen()
        case .settings: SettingsScreen()
        case .vault, .search: VaultHomeScreen()
        }
    }
}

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

    /// A new selection starts fresh (`id`), as if pushed.
    @ViewBuilder private var detailRoot: some View {
        if let root = router.root {
            RouteScreen(route: root).id(root)
        } else {
            DetailPlaceholder()
        }
    }
}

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
            // Picked files come in untagged.
            if kind == "document" { NewFilesScreen() } else { ItemEditorScreen(id: nil, kind: kind, tag: tag) }
        case .newFavorite(let kind):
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
