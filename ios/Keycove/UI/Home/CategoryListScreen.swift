import SwiftUI
import KeycoveCore

/// One category of the vault as a list: everything, favorites, the codes, one kind or one tag. The title opens the category
/// grid to move to another. Cards are grouped by bank and can be filtered; the Authenticator list shows live codes.
/// (Android's `CategoryList`.)
struct CategoryListScreen: View {
    @EnvironmentObject private var session: Session
    @EnvironmentObject private var router: Router
    @StateObject private var places = HomePlaces()
    @State private var current: String
    @State private var query = ""
    @State private var sort = HomeCategory.sort
    @State private var cardFilter = HomeCardFilter.all
    @State private var adding = false
    @State private var switching = false
    @State private var undo: Item?

    init(category: String) {
        _current = State(initialValue: HomeCategory.normalized(category))
    }

    private var label: String { HomeCategory.label(current) }
    private var searching: Bool { !query.trimmingCharacters(in: .whitespaces).isEmpty }
    private var isCards: Bool { HomeCategory.kindOf(current) == "card" }

    /// The kind a new item starts as: the open category's, or an authenticator in the codes list.
    private var newKind: String? {
        if current == HomeCategory.codes { return "authenticator" }
        return HomeCategory.kindOf(current)
    }

    var body: some View {
        let inCategory = session.all.filter { HomeCategory.accepts(current, $0) }
        let shown = inCategory.filter { (isCards ? cardFilter.keeps($0) : true) && $0.homeMatches(query) }
        List {
            HomeListHeader(label: searching ? L("home_results") : label, count: shown.count, sort: $sort)
            if isCards && !searching && !inCategory.isEmpty {
                cardFilters
            }
            if current == HomeCategory.all && !searching && places.section.state == "locked" && places.section.lockedCount > 0 {
                HomeLockedNote(count: places.section.lockedCount) { router.push(.section) }
            }
            if shown.isEmpty {
                HomeEmptyList(vaultEmpty: session.all.isEmpty, searching: searching)
            } else if isCards {
                cardGroups(homeSorted(shown, sort))
            } else {
                ForEach(homeSorted(shown, sort), id: \.id) { item in
                    HomeListRow(item: item, codes: current == HomeCategory.codes, onTrash: trash)
                }
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .readableWidth()
        .scrollDismissesKeyboard(.interactively)
        .safeAreaInset(edge: .bottom) { Color.clear.frame(height: 84) }
        .keycoveScreen()
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .automatic), prompt: L("home_search_in", label))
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
        .overlay(alignment: .bottomTrailing) { HomeAddButton { adding = true } }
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
        .onAppear { places.refresh() }
        .onReceive(session.$all) { _ in places.refresh() }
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
    private func cardGroups(_ cards: [Item]) -> some View {
        let groups = Self.group(cards)
        ForEach(groups, id: \.name) { group in
            HomeListHeading(name: group.name.isEmpty ? L("home_other_bank") : group.name, count: group.items.count)
            ForEach(group.items, id: \.id) { item in
                HomeListRow(item: item, onTrash: trash)
            }
        }
    }

    private struct CardGroup {
        let name: String
        let items: [Item]
    }

    /// Grouped by issuer, banks A–Z with the unnamed last; each group keeps the list's order.
    private static func group(_ cards: [Item]) -> [CardGroup] {
        var order: [String] = []
        var byName: [String: [Item]] = [:]
        for item in cards {
            let name = item.card?.issuer?.trimmingCharacters(in: .whitespaces) ?? ""
            if byName[name] == nil { order.append(name) }
            byName[name, default: []].append(item)
        }
        let named = order.filter { !$0.isEmpty }.sorted { $0.lowercased() < $1.lowercased() }
        let names = named + (order.contains("") ? [""] : [])
        return names.map { CardGroup(name: $0, items: byName[$0] ?? []) }
    }

    private func trash(_ item: Item) {
        if HomeActions.trash(item) { undo = item }
    }
}
