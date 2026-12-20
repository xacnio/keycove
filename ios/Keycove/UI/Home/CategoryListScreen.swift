import SwiftUI
import KeycoveCore

/// One category of the vault as a list: everything, favorites, the codes, one kind or one tag. The title opens the category
/// grid to move to another. Cards are grouped by bank and can be filtered; the Authenticator category shows its live codes
/// as a grid of cards (or as the list).
/// (Android's `CategoryList`.)
struct CategoryListScreen: View {
    @EnvironmentObject private var session: Session
    @EnvironmentObject private var router: Router
    @ObservedObject private var places = HomePlaces.shared
    /// The title shows a tag's icon: drawn again when one changes.
    @ObservedObject private var tagIcons = HomeTagIcons.shared
    /// A list's saved order changed (dragged here, or synced): it is read again.
    @ObservedObject private var listOrders = HomeListOrders.shared
    @StateObject private var memo = HomeListMemo()
    /// The items chosen for one action on them all (a row's menu › Select).
    @StateObject private var choice = HomeChoice()
    /// Code cards across, from the list's width.
    @State private var codeColumns = 2
    @State private var current: String
    @State private var query = ""
    /// What the list is filtered by: the query, a moment after the typing stops.
    @State private var filter = ""
    /// The list's order: in Favorites or a tag's list "Custom order" when it has one (`HomeListSort`).
    @State private var sort: String
    /// Bumped when a drag saved the list's order: a light tick.
    @State private var reordered = 0
    @State private var cardFilter = HomeCardFilter.all
    @State private var adding = false
    /// In a tag's list, Add item asks first: a new item carrying the tag, or ones already in the vault.
    @State private var askingAdd = false
    /// The items already in the vault to give the open tag (`HomeTagPickSheet`).
    @State private var pickingExisting = false
    @State private var searchActive = false
    /// Bumped by the bar's Search: the cursor goes in the search field.
    @State private var searchRequest = 0
    @State private var switching = false
    @State private var undo: Item?
    /// The Authenticator category as cards (the default) or as the list.
    @AppStorage("home_codes_grid") private var codesGrid = true
    /// A site's logins under one row that opens in place (the appearance settings' switch).
    @AppStorage(HomeSiteGrouping.key, store: Shared.defaults) private var groupSites = true

    init(category: String) {
        // A route's key as other screens write it (`favorites`, a bare kind) becomes the library's.
        let normalized = KeycoveCore.normalizeCategory(category: category)
        _current = State(initialValue: normalized)
        _sort = State(initialValue: HomeListSort.sort(for: normalized))
    }

    private var label: String { HomeCategory.label(current) }
    private var searching: Bool { !filter.trimmingCharacters(in: .whitespaces).isEmpty }
    private var isCards: Bool { HomeCategory.kindOf(current) == "card" }
    private var isCodes: Bool { current == HomeCategory.codes }

    /// The kind a new item starts as: the open category's, or an authenticator in the codes list.
    private var newKind: String? {
        if current == HomeCategory.codes { return "authenticator" }
        return HomeCategory.kindOf(current)
    }

    private var layout: HomeListMemo.Layout {
        if isCards { return .cards }
        return isCodes && codesGrid ? .grid : .sites
    }

    /// Favorites and a tag's list can have their own order (`listOrderable`).
    private var orderable: Bool { KeycoveCore.listOrderable(category: current) }

    /// Items are dragged into the list's own order only in an orderable list, with nothing typed in the search (a filtered
    /// list is not the whole order).
    private var canReorder: Bool {
        layout == .sites && !searching && query.trimmingCharacters(in: .whitespaces).isEmpty && orderable
    }

    var body: some View {
        let list = memo.output(HomeListMemo.Input(
            items: session.all, category: current, filter: filter, sort: sort,
            cardFilter: isCards ? cardFilter : .all, layout: layout, groupSites: groupSites,
            orderRevision: listOrders.revision
        ))
        List {
            HomeListHeader(
                label: searching ? L("home_results") : label, count: list.shown.count, sort: $sort,
                options: HomeCategory.sortOptions(for: current),
                onPick: { pickSort($0) }
            )
            if isCards && !searching && !list.categoryEmpty {
                cardFilters
            }
            if current == HomeCategory.all && !searching && places.section.state == "locked" && places.section.lockedCount > 0 {
                HomeLockedNote(count: places.section.lockedCount) { router.push(.section) }
            }
            if list.shown.isEmpty {
                if HomeCategory.tagOf(current) != nil && !searching {
                    // A tag with no item yet (made on its own): Add item starts one carrying it, or gives it to items already in the vault.
                    HomeEmptyTag(symbol: HomeCategory.symbol(current), tint: HomeCategory.tint(current)) { add() }
                } else {
                    HomeEmptyList(vaultEmpty: session.all.isEmpty, searching: searching)
                }
            } else if isCards {
                cardGroups(list.groups)
            } else if isCodes && codesGrid {
                HomeCodeGrid(items: list.shown, columns: codeColumns, onTrash: trash)
            } else {
                // A search's groups start open: kept apart from the list's own, and from the last search's.
                HomeSiteRows(
                    entries: list.entries, list: searching ? current + "?" + filter : current, openAll: searching, codes: isCodes,
                    onReorder: canReorder ? { visible, moving, toIndex in reorder(visible: visible, moving: moving, to: toIndex) } : nil,
                    onTrash: trash
                )
            }
        }
        // A search lists every login under its site: a fresh list from its top rather than one that jumps.
        .id(searching)
        .listStyle(.plain)
        .hidesScrollBackground()
        .homeSelection()
        .environment(\.homeChoice, choice)
        .scrollThumb(searching)
        .background(GeometryReader { proxy in
            Color.clear
                .onAppear { measure(proxy.size.width) }
                .onChangeCompat(of: proxy.size.width) { _, width in measure(width) }
        })
        .readableWidth()
        .dismissesKeyboardOnScroll()
        .safeAreaInset(edge: .bottom) { Color.clear.frame(height: router.regular ? 84 : HomeNavBar.inset) }
        .keycoveScreen()
        .navigationBarTitleDisplayMode(.inline)
        .homeSearchable(text: $query, isPresented: $searchActive, placement: .navigationBarDrawer(displayMode: .automatic), prompt: L("home_search_in", label))
        .homeSearchFocus(request: searchRequest, isPresented: $searchActive)
        // The list filters once typing pauses, so each key doesn't redraw it; an emptied field shows everything at once.
        .task(id: query) {
            if !query.trimmingCharacters(in: .whitespaces).isEmpty {
                try? await Task.sleep(nanoseconds: 150_000_000)
                if Task.isCancelled { return }
            }
            filter = query
        }
        .toolbar {
            ToolbarItem(placement: .principal) {
                if choice.active {
                    HomeChoiceTitle(choice: choice)
                } else {
                    switcher
                }
            }
        }
        // Not while searching: the search field's close button takes that corner (see the home screen); not while
        // choosing: Select all and the actions are there.
        .toolbarItem(.topBarTrailing, if: isCodes && !searchActive && !choice.active) {
            Button {
                withAnimation(.easeOut(duration: 0.2)) { codesGrid.toggle() }
            } label: {
                Image(systemName: codesGrid ? "list.bullet" : "square.grid.2x2")
            }
            .accessibilityLabel(L(codesGrid ? "codes_view_list" : "codes_view_grid"))
        }
        .homeChoosing(choice, shown: choice.active ? list.shown.map(\.id) : [])
        .overlay(alignment: .bottomTrailing) {
            if router.regular && !choice.active { HomeAddButton { add() } }
        }
        // While choosing, the actions are in the top bar (`homeChoosing`) and the floating bar stays away.
        .overlay(alignment: .bottom) {
            if !choice.active && !router.regular {
                HomeNavBar(
                    selected: searchActive || searching ? .search : .vault,
                    onVault: { router.popToRoot() },
                    onSearch: { searchRequest += 1 },
                    onAdd: { add() }
                )
            }
        }
        .homeUndoBar(item: $undo)
        .selectionFeedback(trigger: reordered)
        // The open tag was renamed or deleted (from the categories sheet, an iPad's sidebar): its list follows.
        .onReceive(NotificationCenter.default.publisher(for: HomeTagMove.name)) { note in
            let next = HomeTagMove.category(current, after: note)
            if next != current { current = next }
        }
        // Another list, or a list that has an order now (another device's, with a sync): the order it opens in.
        .onChangeCompat(of: current) { _, next in sort = HomeListSort.sort(for: next) }
        .onChangeCompat(of: listOrders.revision) { _, _ in sort = HomeListSort.sort(for: current) }
        .sheet(isPresented: $adding) {
            HomeAddItemSheet(first: newKind) { kind in
                adding = false
                // From a tag's list the new item carries the tag (as the desktop's editor does from one).
                if let tag = HomeCategory.tagOf(current) {
                    router.push(.newTagged(kind: kind, tag: tag))
                } else if current == HomeCategory.favorites {
                    router.push(.newFavorite(kind))
                } else {
                    router.push(.new(kind))
                }
            }
        }
        .confirmationDialog(L("tag_empty_add"), isPresented: $askingAdd, titleVisibility: .hidden) {
            Button(L("tag_add_new_item")) { adding = true }
            Button(L("tag_add_choose_existing")) { pickingExisting = true }
            Button(L("cancel"), role: .cancel) {}
        }
        .sheet(isPresented: $pickingExisting) {
            if let tag = HomeCategory.tagOf(current) {
                HomeTagPickSheet(tag: tag)
            }
        }
        .sheet(isPresented: $switching) {
            HomeCategorySheet(
                items: session.all,
                current: current,
                section: places.section,
                trashCount: places.trashCount,
                archiveCount: session.archived.count,
                onPick: { category in
                    current = category
                    cardFilter = .all
                    query = ""
                    choice.end()
                },
                onNavigate: { router.push($0) }
            )
        }
    }

    /// The title: the category, a tap away from the others.
    private var switcher: some View {
        Button { switching = true } label: {
            HStack(spacing: 6) {
                Image(systemName: HomeCategory.symbol(current))
                    .font(.system(size: 14))
                    // A tag's own colour; otherwise the title's.
                    .foregroundStyle(HomeCategory.tint(current) ?? Palette.text)
                Text(label).font(.geist(17, .semibold)).lineLimit(1)
                Image(systemName: "chevron.down").font(.system(size: 11, weight: .semibold)).foregroundStyle(Palette.mute)
            }
            .foregroundStyle(Palette.text)
        }
        .accessibilityLabel(L("home_switch_category"))
    }

    private func measure(_ width: CGFloat) {
        let columns = HomeCodeGrid.columns(width: width)
        if columns != codeColumns { codeColumns = columns }
    }

    // MARK: Cards

    private var cardFilters: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(HomeCardFilter.allCases, id: \.self) { filter in
                    ChoiceChip(text: filter.label, selected: filter == cardFilter) { cardFilter = filter }
                }
            }
            .padding(.horizontal, 12)
        }
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets(top: 2, leading: 0, bottom: 4, trailing: 0))
    }

    /// The cards of one bank after another, the unnamed last.
    @ViewBuilder
    private func cardGroups(_ groups: [KeycoveCore.CardGroup]) -> some View {
        ForEach(groups, id: \.name) { group in
            HomeListHeading(name: group.name.isEmpty ? L("home_other_bank") : group.name, count: group.items.count)
            ForEach(group.items, id: \.id) { item in
                HomeListRow(item: item, onTrash: trash)
            }
        }
    }

    /// Add item: in a tag's list, asks whether the item is new or already in the vault (a new one then asks its kind and
    /// carries the tag); in a kind's list (and the Authenticator's) the editor for that kind opens at once; in All,
    /// Favorites and the rest the kind is asked (a new item from Favorites starts as one).
    private func add() {
        if HomeCategory.tagOf(current) != nil {
            askingAdd = true
        } else if let kind = newKind, kind == "document" || HomeKinds.of(kind)?.addable == true {
            // Files are picked from storage (`Route.new` opens that); a kind no one types in (passkeys) asks instead.
            router.push(.new(kind))
        } else {
            adding = true
        }
    }

    private func trash(_ item: Item) {
        if HomeActions.trash(item) { undo = item }
    }

    // MARK: Order

    /// A sort picked in the header. In an orderable list (Favorites, a tag's) it is that list's for as long as the app
    /// runs; any but "Custom order" also becomes the lists' sort, as before.
    @MainActor
    private func pickSort(_ option: String) {
        HomeListSort.pick(option, for: current)
        if option != HomeCategory.sortCustom { HomeCategory.sort = option }
    }

    /// Rows dropped in Favorites or a tag's list (`HomeSiteRows.onReorder`): the library moves them (`moveInOrder`) and
    /// the result is saved as the list's order (`setListOrder`), synced. From another sort the order starts as the list
    /// was on screen, and the list switches to "Custom order".
    @MainActor
    private func reorder(visible: [String], moving: [String], to index: Int) {
        let category = current
        guard KeycoveCore.listOrderable(category: category) else { return }
        let next = KeycoveCore.moveInOrder(visible: visible, moving: moving, toIndex: UInt32(clamping: max(index, 0)))
        guard next != visible else { return }
        do {
            try KeycoveCore.setListOrder(category: category, ids: next)
        } catch {
            Toaster.shared.show(describe(error))
            return
        }
        HomeListSort.pick(HomeCategory.sortCustom, for: category)
        sort = HomeCategory.sortCustom
        HomeListOrders.shared.changed()
        CloudSync.shared.soon()
        reordered += 1
    }
}
