// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import KeycoveCore

struct CategoryListScreen: View {
    @EnvironmentObject private var session: Session
    @EnvironmentObject private var router: Router
    @ObservedObject private var places = HomePlaces.shared
    /// Redraws the title when a tag icon changes.
    @ObservedObject private var tagIcons = HomeTagIcons.shared
    @ObservedObject private var listOrders = HomeListOrders.shared
    @StateObject private var memo = HomeListMemo()
    @StateObject private var choice = HomeChoice()
    @State private var codeColumns = 2
    @State private var current: String
    @State private var query = ""
    @State private var filter = ""
    /// "Custom order" in Favorites or a tag's list when it has one (`HomeListSort`).
    @State private var sort: String
    @State private var reordered = 0
    /// Move mode: drag handles on every row. A long press opens the context menu instead of dragging,
    /// and iOS 15 drags rows only in this mode.
    @State private var arranging = false
    @State private var cardFilter = HomeCardFilter.all
    @State private var adding = false
    /// In a tag's list, Add item asks: a new item with the tag, or existing ones.
    @State private var askingAdd = false
    @State private var pickingExisting = false
    @State private var searchActive = false
    @State private var searchRequest = 0
    @State private var switching = false
    @State private var undo: Item?
    @AppStorage("home_codes_grid") private var codesGrid = true
    @AppStorage(HomeSiteGrouping.key, store: Shared.defaults) private var groupSites = true

    init(category: String) {
        // Normalize keys other screens write (`favorites`, a bare kind).
        let normalized = KeycoveCore.normalizeCategory(category: category)
        _current = State(initialValue: normalized)
        _sort = State(initialValue: HomeListSort.sort(for: normalized))
    }

    private var label: String { HomeCategory.label(current) }
    private var searching: Bool { !filter.trimmingCharacters(in: .whitespaces).isEmpty }
    private var isCards: Bool { HomeCategory.kindOf(current) == "card" }
    private var isCodes: Bool { current == HomeCategory.codes }

    private var newKind: String? {
        if current == HomeCategory.codes { return "authenticator" }
        return HomeCategory.kindOf(current)
    }

    private var layout: HomeListMemo.Layout {
        if isCards { return .cards }
        return isCodes && codesGrid ? .grid : .sites
    }

    private var orderable: Bool { KeycoveCore.listOrderable(category: current) }

    /// Only with an empty search: a filtered list isn't the whole order.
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
                    HomeEmptyTag(symbol: HomeCategory.symbol(current), tint: HomeCategory.tint(current)) { add() }
                } else {
                    HomeEmptyList(vaultEmpty: session.all.isEmpty, searching: searching)
                }
            } else if isCards {
                cardGroups(list.groups)
            } else if isCodes && codesGrid {
                HomeCodeGrid(items: list.shown, columns: codeColumns, onTrash: trash)
            } else {
                // Search groups start expanded, separate from the list's own state.
                HomeSiteRows(
                    entries: list.entries, list: searching ? current + "?" + filter : current, openAll: searching, codes: isCodes,
                    onReorder: canReorder ? { visible, moving, toIndex in reorder(visible: visible, moving: moving, to: toIndex) } : nil,
                    onTrash: trash
                )
            }
        }
        .environment(\.editMode, .constant(arranging && canReorder ? .active : .inactive))
        .environment(\.homeArrange, canReorder && !choice.active ? { withAnimation { arranging = true } } : nil)
        // Fresh list per search mode instead of one that jumps.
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
        // Hidden while searching (the close button takes the corner) and while choosing.
        .toolbarItem(.topBarTrailing, if: arranging) {
            Button(L("ios_done")) { withAnimation { arranging = false } }
                .font(.geist(16, .semibold))
        }
        .toolbarItem(.topBarTrailing, if: isCodes && !searchActive && !choice.active && !arranging) {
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
        .overlay(alignment: .bottom) {
            if !choice.active && !router.regular {
                HomeNavBar(
                    selected: searchActive || searching ? .search : .vault,
                    list: searching,
                    onVault: { router.popToRoot() },
                    onSearch: { searchRequest += 1 },
                    onAdd: { add() }
                )
            }
        }
        .homeUndoBar(item: $undo)
        .selectionFeedback(trigger: reordered)
        .onReceive(NotificationCenter.default.publisher(for: HomeTagMove.name)) { note in
            let next = HomeTagMove.category(current, after: note)
            if next != current { current = next }
        }
        // Another list, or one that gained an order via sync.
        .onChangeCompat(of: current) { _, next in
            sort = HomeListSort.sort(for: next)
            arranging = false
        }
        // Searching or choosing ends the move mode.
        .onChangeCompat(of: canReorder) { _, can in if !can { arranging = false } }
        .onChangeCompat(of: choice.active) { _, active in if active { arranging = false } }
        .onChangeCompat(of: listOrders.revision) { _, _ in sort = HomeListSort.sort(for: current) }
        .sheet(isPresented: $adding) {
            HomeAddItemSheet(first: newKind) { kind in
                adding = false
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

    private var switcher: some View {
        Button { switching = true } label: {
            HStack(spacing: 6) {
                Image(systemName: HomeCategory.symbol(current))
                    .font(.system(size: 14))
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

    @ViewBuilder
    private func cardGroups(_ groups: [KeycoveCore.CardGroup]) -> some View {
        ForEach(groups, id: \.name) { group in
            HomeListHeading(name: group.name.isEmpty ? L("home_other_bank") : group.name, count: group.items.count)
            ForEach(group.items, id: \.id) { item in
                HomeListRow(item: item, onTrash: trash)
            }
        }
    }

    private func add() {
        if HomeCategory.tagOf(current) != nil {
            askingAdd = true
        } else if let kind = newKind, kind == "document" || HomeKinds.of(kind)?.addable == true {
            // `Route.new` picks files from storage; untyped kinds (passkeys) ask instead.
            router.push(.new(kind))
        } else {
            adding = true
        }
    }

    private func trash(_ item: Item) {
        if HomeActions.trash(item) { undo = item }
    }

    // MARK: Order

    /// In an orderable list the pick lasts while the app runs;
    /// any but "Custom order" also becomes the global sort.
    @MainActor
    private func pickSort(_ option: String) {
        HomeListSort.pick(option, for: current)
        if option != HomeCategory.sortCustom { HomeCategory.sort = option }
    }

    /// From another sort, the order starts as shown and the list switches to "Custom order".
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
