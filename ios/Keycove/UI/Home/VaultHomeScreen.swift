import SwiftUI
import AuthenticationServices
import KeycoveCore

/// The open vault's first screen: the categories, what was used last, search. Search turns the screen into one list of
/// results. (Android's `VaultHome`.)
struct VaultHomeScreen: View {
    @EnvironmentObject private var session: Session
    @EnvironmentObject private var router: Router
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.inSidebar) private var inSidebar
    @ObservedObject private var places = HomePlaces.shared
    @ObservedObject private var profiles = ProfileList.shared
    @StateObject private var memo = HomeListMemo()
    /// The items chosen for one action on them all (a row's menu › Select).
    @StateObject private var choice = HomeChoice()
    @State private var query = ""
    /// What the list is filtered by: the query, a moment after the typing stops.
    @State private var filter = ""
    @State private var sort = HomeCategory.sort
    @State private var adding = false
    /// The search field is active (its keyboard up), from the field itself or the bar's Search.
    @State private var searchActive = false
    /// Bumped by the bar's Search: the cursor goes in the search field.
    @State private var searchRequest = 0
    @State private var undo: Item?
    @State private var autofillOff = false
    @State private var bannerDismissed = Shared.defaults.bool(forKey: "autofill_banner_dismissed")
    /// A site's logins under one row that opens in place (the appearance settings' switch).
    @AppStorage(HomeSiteGrouping.key, store: Shared.defaults) private var groupSites = true

    private static let bannerKey = "autofill_banner_dismissed"

    private var searching: Bool { !filter.trimmingCharacters(in: .whitespaces).isEmpty }

    /// What the list shows of items: the results, or what was used last.
    private var shownIDs: [String] {
        if searching { return found.shown.map(\.id) }
        return HomeOverview.recent(session.all).map(\.id)
    }

    private var found: HomeListMemo.Output {
        memo.output(HomeListMemo.Input(
            items: session.all, category: HomeCategory.all, filter: filter, sort: sort, cardFilter: .all, layout: .sites,
            groupSites: groupSites
        ))
    }

    var body: some View {
        List {
            if searching {
                results
            } else {
                overview
            }
        }
        // The home screen and the results are different lists: a fresh one for each, from its top, instead of one
        // that jumps while its rows change from tiles to results.
        .id(searching)
        .listStyle(.plain)
        .hidesScrollBackground()
        .homeSelection()
        .environment(\.homeChoice, choice)
        .scrollThumb(searching)
        .dismissesKeyboardOnScroll()
        .safeAreaInset(edge: .bottom) { Color.clear.frame(height: router.regular ? 84 : HomeNavBar.inset) }
        .keycoveScreen()
        .navigationBarTitleDisplayMode(.inline)
        .homeSearchable(text: $query, isPresented: $searchActive, placement: inSidebar ? .sidebar : .navigationBarDrawer(displayMode: .automatic), prompt: L("search_hint"))
        .homeSearchFocus(request: searchRequest, isPresented: $searchActive)
        // The list filters once typing pauses, so each key doesn't redraw it; an emptied field shows everything at once.
        .task(id: query) {
            if !query.trimmingCharacters(in: .whitespaces).isEmpty {
                try? await Task.sleep(nanoseconds: 150_000_000)
                if Task.isCancelled { return }
            }
            filter = query
        }
        .toolbar { toolbar }
        // Not while searching: on iOS 26 the field and its close button take the bar, and the items' hidden buttons
        // would still catch the taps meant for the close button. Not while choosing either: Select all and the actions are there.
        .toolbarItemGroup(.topBarTrailing, if: !searchActive && !choice.active) { trailingItems }
        .toolbarItem(.principal, if: choice.active) { HomeChoiceTitle(choice: choice) }
        .homeChoosing(choice, shown: choice.active ? shownIDs : [])
        .overlay(alignment: .bottomTrailing) {
            if router.regular && !choice.active { HomeAddButton(shortcut: true) { adding = true } }
        }
        // While choosing, the actions are in the top bar (`homeChoosing`) and the floating bar stays away.
        .overlay(alignment: .bottom) {
            if !choice.active && !router.regular {
                HomeNavBar(
                    selected: searchActive || searching ? .search : .vault,
                    shortcuts: true,
                    onVault: {
                        query = ""
                        searchActive = false
                    },
                    onSearch: { searchRequest += 1 },
                    onAdd: { adding = true }
                )
            }
        }
        .homeUndoBar(item: $undo)
        .sheet(isPresented: $adding) {
            HomeAddItemSheet(first: nil) { kind in
                adding = false
                router.open(.new(kind))
            }
        }
        .onAppear { places.refresh() }
        .task { await checkAutofill() }
        .task(id: router.pendingSearch) {
            // The floating bar's Search from another tab; after home has settled, or the field would not take focus.
            guard router.pendingSearch, !router.regular else { return }
            try? await Task.sleep(nanoseconds: 350_000_000)
            searchRequest += 1
            router.pendingSearch = false
        }
        .onChangeCompat(of: scenePhase) { _, phase in
            if phase == .active { Task { await checkAutofill() } }
        }    }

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
                archiveCount: session.archived.count,
                onPick: { router.open(.category($0)) },
                onNavigate: { router.open($0) }
            )
            .padding(.horizontal, 4)
            .padding(.top, 4)
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: 4, leading: 8, bottom: 8, trailing: 8))

            let recent = HomeOverview.recent(session.all)
            if !recent.isEmpty {
                SectionLabel(L("home_recent"))
                    .padding(.leading, 8).padding(.top, 8)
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
        let found = self.found
        HomeListHeader(label: L("home_results"), count: found.shown.count, sort: $sort)
        if found.shown.isEmpty {
            HomeEmptyList(vaultEmpty: session.all.isEmpty, searching: true)
        } else {
            HomeSiteRows(entries: found.entries, list: "home?" + filter, openAll: true, onTrash: trash)
        }
    }

    private func trash(_ item: Item) {
        if HomeActions.trash(item) { undo = item }
    }

    // MARK: Toolbar

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        // While choosing, Close takes this corner (`homeChoosing`).
        ToolbarItem(placement: .topBarLeading) {
            if !choice.active { logo }
        }
    }

    @ViewBuilder private var logo: some View {
        if profiles.several {
            // Which vault is open, always in sight with more than one profile; a tap switches. The logo stays out of the
            // menu: a bar button would draw it as a template, in one colour.
            HStack(spacing: 8) {
                AppLogo(size: 24)
                ProfileMenu {
                    Divider()
                    Button { router.open(.settingsPage("profiles")) } label: { Label(L("profiles"), systemImage: "person.2") }
                } face: {
                    ProfileBadge(profile: profiles.active)
                }
            }
            .fixedSize()
        } else {
            HStack(spacing: 8) {
                AppLogo(size: 24)
                Text("Keycove").font(.geist(18, .semibold)).foregroundStyle(Palette.text)
                    .lineLimit(1)
            }
            // The bar would otherwise size the item to the logo and cut the name down to its first letter.
            .fixedSize()
            .accessibilityElement(children: .combine)
        }
    }

    @ViewBuilder private var trailingItems: some View {
        HomeSyncButton()
        Button {
            session.lockNow()
        } label: {
            Image(systemName: "lock")
        }
        .keyboardShortcut("l", modifiers: .command)
        .accessibilityLabel(L("lock"))
        // On a phone the settings are on the floating bar.
        if router.regular {
            Button {
                router.open(.settings)
            } label: {
                Image(systemName: "gearshape")
            }
            .keyboardShortcut(",", modifiers: .command)
            .accessibilityLabel(L("settings"))
        }
        Menu {
            // On a phone the generator is on the floating bar.
            if router.regular {
                Button { router.open(.generator) } label: { Label(L("home_generator"), systemImage: "wand.and.stars") }
            }
            Button { router.open(.audit) } label: { Label(L("home_audit"), systemImage: "checkmark.shield") }
            Button { router.open(.emails) } label: { Label(L("home_emails"), systemImage: "envelope") }
            if places.section.state != "off" {
                Button { router.open(.section) } label: { Label(L("home_protected_section"), systemImage: homeGlyph("Lock")) }
            }
            if places.section.state == "open" {
                Button { lockSection() } label: { Label(L("home_lock_section"), systemImage: "lock") }
            }
            if !session.archived.isEmpty {
                Button { router.open(.archive) } label: {
                    Label("\(L("archive")) · \(session.archived.count)", systemImage: "archivebox")
                }
            }
            if places.trashCount > 0 {
                Button { router.open(.trash) } label: { Label("\(L("home_trash")) · \(places.trashCount)", systemImage: "trash") }
            }
        } label: {
            Image(systemName: "ellipsis.circle")
        }
        .accessibilityLabel(L("home_more"))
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

/// Sync at a glance, next to the lock (the desktop's status pill): a cloud that is ticked, turning, or warning.
/// Its menu says when the vault last synced and syncs now; without a sync provider it opens the sync settings.
struct HomeSyncButton: View {
    @ObservedObject private var sync = CloudSync.shared
    @EnvironmentObject private var router: Router
    @State private var turning = false

    var body: some View {
        let status = sync.status
        Group {
            if status.connected {
                Menu {
                    Text(summary(status))
                    Button { sync.now() } label: { Label(L("drive_sync_now"), systemImage: "arrow.triangle.2.circlepath") }
                        .disabled(status.busy || !status.conflict.isEmpty)
                    Button { openSettings() } label: { Label(L("settings_sync_backup"), systemImage: "gearshape") }
                } label: {
                    glyph(status)
                }
            } else {
                Button(action: openSettings) { glyph(status) }
            }
        }
        .accessibilityLabel(L("settings_sync_backup"))
        .accessibilityValue(summary(status))
    }

    private func openSettings() { router.open(.settingsPage("sync")) }

    private static func trouble(_ status: CloudSync.Status) -> Bool {
        status.error != nil || status.needsSignIn || !status.conflict.isEmpty
    }

    @ViewBuilder private func glyph(_ status: CloudSync.Status) -> some View {
        if !status.connected {
            Image(systemName: "icloud.slash").foregroundStyle(Palette.mute)
        } else if status.busy {
            Image(systemName: "arrow.triangle.2.circlepath")
                .rotationEffect(.degrees(turning ? 360 : 0))
                .animation(.linear(duration: 1).repeatForever(autoreverses: false), value: turning)
                .onAppear { turning = true }
                .onDisappear { turning = false }
        } else if Self.trouble(status) {
            Image(systemName: "exclamationmark.icloud").foregroundStyle(Palette.warn)
        } else {
            Image(systemName: "checkmark.icloud")
        }
    }

    private func summary(_ status: CloudSync.Status) -> String {
        guard let name = status.provider?.name else { return L("cloud_sum_off") }
        // While attachments move, the core's words for it ("Uploading attachments… 42%") in place of "syncing…".
        if let progress = sync.progress { return "\(name) · \(progress.text)" }
        if status.busy { return L("cloud_sum_syncing", name) }
        if Self.trouble(status) { return status.error ?? L("cloud_sum_problem", name) }
        if status.lastSync > 0 { return L("cloud_sum_synced", name, relativeTime(status.lastSync)) }
        return L("cloud_sum_never", name)
    }
}
