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
    @StateObject private var memo = HomeListMemo()
    /// Code cards across, from the list's width.
    @State private var codeColumns = 2
    @State private var current: String
    @State private var query = ""
    /// What the list is filtered by: the query, a moment after the typing stops.
    @State private var filter = ""
    @State private var sort = HomeCategory.sort
    @State private var cardFilter = HomeCardFilter.all
    @State private var adding = false
    @State private var searchActive = false
    /// Bumped by the bar's Search: the cursor goes in the search field.
    @State private var searchRequest = 0
    @State private var switching = false
    @State private var undo: Item?
    /// The Authenticator category as cards (the default) or as the list.
    @AppStorage("home_codes_grid") private var codesGrid = true

    init(category: String) {
        _current = State(initialValue: HomeCategory.normalized(category))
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

    var body: some View {
        let list = memo.output(HomeListMemo.Input(
            items: session.all, category: current, filter: filter, sort: sort,
            cardFilter: isCards ? cardFilter : .all, layout: layout
        ))
        List {
            HomeListHeader(label: searching ? L("home_results") : label, count: list.shown.count, sort: $sort)
            if isCards && !searching && !list.categoryEmpty {
                cardFilters
            }
            if current == HomeCategory.all && !searching && places.section.state == "locked" && places.section.lockedCount > 0 {
                HomeLockedNote(count: places.section.lockedCount) { router.push(.section) }
            }
            if list.shown.isEmpty {
                HomeEmptyList(vaultEmpty: session.all.isEmpty, searching: searching)
            } else if isCards {
                cardGroups(list.groups)
            } else if isCodes && codesGrid {
                HomeCodeGrid(items: list.shown, columns: codeColumns, onTrash: trash)
            } else {
                HomeSiteRows(entries: list.entries, openAll: searching, codes: isCodes, onTrash: trash)
            }
        }
        // A search lists every login under its site: a fresh list from its top rather than one that jumps.
        .id(searching)
        .listStyle(.plain)
        .hidesScrollBackground()
        .homeSelection()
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
                Button { switching = true } label: {
                    HStack(spacing: 6) {
                        Image(systemName: HomeCategory.symbol(current)).font(.system(size: 14))
                        Text(label).font(.geist(17, .semibold)).lineLimit(1)
                        Image(systemName: "chevron.down").font(.system(size: 11, weight: .semibold)).foregroundStyle(Palette.mute)
                    }
                    .foregroundStyle(Palette.text)
                }
                .accessibilityLabel(L("home_switch_category"))
            }
        }
        // Not while searching: the search field's close button takes that corner (see the home screen).
        .toolbarItem(.topBarTrailing, if: isCodes && !searchActive) {
            Button {
                withAnimation(.easeOut(duration: 0.2)) { codesGrid.toggle() }
            } label: {
                Image(systemName: codesGrid ? "list.bullet" : "square.grid.2x2")
            }
            .accessibilityLabel(L(codesGrid ? "codes_view_list" : "codes_view_grid"))
        }
        .overlay(alignment: .bottomTrailing) {
            if router.regular { HomeAddButton { adding = true } }
        }
        .overlay(alignment: .bottom) {
            if !router.regular {
                HomeNavBar(
                    selected: searchActive || searching ? .search : .vault,
                    onVault: { router.popToRoot() },
                    onSearch: { searchRequest += 1 },
                    onAdd: { adding = true }
                )
            }
        }
        .homeUndoBar(item: $undo)
        .sheet(isPresented: $adding) {
            HomeAddItemSheet(first: newKind) { kind in
                adding = false
                router.push(.new(kind))
            }
        }
        .sheet(isPresented: $switching) {
            HomeCategorySheet(
                items: session.all,
                current: current,
                section: places.section,
                trashCount: places.trashCount,
                onPick: { category in
                    current = category
                    cardFilter = .all
                    query = ""
                },
                onNavigate: { router.push($0) }
            )
        }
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
    private func cardGroups(_ groups: [HomeListMemo.CardGroup]) -> some View {
        ForEach(groups, id: \.name) { group in
            HomeListHeading(name: group.name.isEmpty ? L("home_other_bank") : group.name, count: group.items.count)
            ForEach(group.items, id: \.id) { item in
                HomeListRow(item: item, onTrash: trash)
            }
        }
    }

    private func trash(_ item: Item) {
        if HomeActions.trash(item) { undo = item }
    }
}
