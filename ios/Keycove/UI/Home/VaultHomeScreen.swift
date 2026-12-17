import SwiftUI
import AuthenticationServices
import KeycoveCore

/// The open vault's first screen: the categories, what was used last, search. Search turns the screen into one list of
/// results. (Android's `VaultHome`.)
struct VaultHomeScreen: View {
    @EnvironmentObject private var session: Session
    @EnvironmentObject private var router: Router
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.horizontalSizeClass) private var sizeClass
    @StateObject private var places = HomePlaces()
    @State private var query = ""
    @State private var sort = HomeCategory.sort
    @State private var adding = false
    @State private var undo: Item?
    @State private var autofillOff = false
    @State private var bannerDismissed = Shared.defaults.bool(forKey: "autofill_banner_dismissed")

    private static let bannerKey = "autofill_banner_dismissed"

    private var searching: Bool { !query.trimmingCharacters(in: .whitespaces).isEmpty }

    var body: some View {
        List {
            if searching {
                results
            } else {
                overview
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .scrollDismissesKeyboard(.interactively)
        .safeAreaInset(edge: .bottom) { Color.clear.frame(height: 84) }
        .keycoveScreen()
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: $query, placement: sizeClass == .regular ? .sidebar : .navigationBarDrawer(displayMode: .automatic), prompt: L("home_search_in", L("home_all_items")))
        .toolbar { toolbar }
        .overlay(alignment: .bottomTrailing) { HomeAddButton(shortcut: true) { adding = true } }
        .homeUndoBar(item: $undo)
        .sheet(isPresented: $adding) {
            HomeAddItemSheet(first: nil) { kind in
                adding = false
                router.open(.new(kind))
            }
        }
        .onAppear { places.refresh() }
        .onReceive(session.$all) { _ in places.refresh() }
        .task { await checkAutofill() }
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { Task { await checkAutofill() } }
        }
    }

    // MARK: Lists

    @ViewBuilder private var overview: some View {
        if autofillOff && !bannerDismissed {
            HomeAutofillBanner(
                onOpen: { router.open(.settingsPage("autofill")) },
                onDismiss: {
                    bannerDismissed = true
                    Shared.defaults.set(true, forKey: Self.bannerKey)
                }
            )
        }
        if session.all.isEmpty {
            HomeEmptyList(vaultEmpty: true, searching: false)
        } else {
            HomeCategoryGrid(
                items: session.all,
                section: places.section,
                trashCount: places.trashCount,
                onPick: { router.open(.category($0)) },
                onNavigate: { router.open($0) }
            )
            .padding(.horizontal, 4)
            .padding(.top, 4)
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: 4, leading: 8, bottom: 8, trailing: 8))

            let recent = Array(homeSorted(session.all, HomeCategory.sortUsed).prefix(5))
            if !recent.isEmpty {
                Text(L("home_recent"))
                    .font(.kcLabel)
                    .foregroundStyle(Palette.mute)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.leading, 12).padding(.top, 10).padding(.bottom, 2)
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                    .listRowInsets(EdgeInsets(top: 0, leading: 8, bottom: 0, trailing: 8))
                ForEach(recent, id: \.id) { item in
                    HomeListRow(item: item, onTrash: trash)
                }
            }
        }
    }

    @ViewBuilder private var results: some View {
        let found = homeSorted(session.all.filter { $0.homeMatches(query) }, sort)
        HomeListHeader(label: L("home_results"), count: found.count, sort: $sort)
        if found.isEmpty {
            HomeEmptyList(vaultEmpty: session.all.isEmpty, searching: true)
        } else {
            ForEach(found, id: \.id) { item in
                HomeListRow(item: item, onTrash: trash)
            }
        }
    }

    private func trash(_ item: Item) {
        if HomeActions.trash(item) { undo = item }
    }

    // MARK: Toolbar

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        ToolbarItem(placement: .topBarLeading) {
            HStack(spacing: 8) {
                AppLogo(size: 24)
                Text("Keycove").font(.geist(18, .semibold)).foregroundStyle(Palette.text)
            }
            .accessibilityElement(children: .combine)
        }
        ToolbarItemGroup(placement: .topBarTrailing) {
            Button {
                session.lockNow()
            } label: {
                Image(systemName: "lock")
            }
            .keyboardShortcut("l", modifiers: .command)
            .accessibilityLabel(L("lock"))
            Button {
                router.open(.settings)
            } label: {
                Image(systemName: "gearshape")
            }
            .keyboardShortcut(",", modifiers: .command)
            .accessibilityLabel(L("settings"))
            Menu {
                Button { router.open(.generator) } label: { Label(L("home_generator"), systemImage: "wand.and.stars") }
                Button { router.open(.audit) } label: { Label(L("home_audit"), systemImage: "checkmark.shield") }
                Button { router.open(.emails) } label: { Label(L("home_emails"), systemImage: "envelope") }
                if places.section.state != "off" {
                    Button { router.open(.section) } label: { Label(L("home_protected_section"), systemImage: homeGlyph("Lock")) }
                }
                if places.section.state == "open" {
                    Button { lockSection() } label: { Label(L("home_lock_section"), systemImage: "lock") }
                }
                if places.trashCount > 0 {
                    Button { router.open(.trash) } label: { Label("\(L("home_trash")) · \(places.trashCount)", systemImage: "trash") }
                }
            } label: {
                Image(systemName: "ellipsis.circle")
            }
            .accessibilityLabel(L("home_more"))
        }
    }

    private func lockSection() {
        do {
            try KeycoveCore.lockSection()
            Toaster.shared.show(L("home_section_locked"))
            session.reload()
            places.refresh()
        } catch {
            Toaster.shared.show(describe(error))
        }
    }

    // MARK: AutoFill

    /// True while Keycove isn't switched on as an AutoFill provider.
    private func checkAutofill() async {
        let enabled = await withCheckedContinuation { (continuation: CheckedContinuation<Bool, Never>) in
            ASCredentialIdentityStore.shared.getState { state in
                continuation.resume(returning: state.isEnabled)
            }
        }
        autofillOff = !enabled
    }
}
