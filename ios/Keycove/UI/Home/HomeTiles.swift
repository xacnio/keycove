import SwiftUI
import KeycoveCore

// The boxes of home: category tiles, the kind picker and the sheets that hold them.
// (Android's `home/Grid.kt` and `home/AddSheet.kt`.)

/// One box in a grid: a plain icon, a label and, when it has one, a count.
struct HomeTile: Identifiable {
    let key: String
    let symbol: String
    let label: String
    var count: Int?
    var selected = false
    var locked = false
    let action: () -> Void

    var id: String { key }
}

/// The box itself; the home's categories, the category sheet and the kind pickers all use it. Quiet on purpose: one tone
/// for every icon, the accent only on the chosen box.
struct HomeTileView: View {
    let tile: HomeTile
    @Environment(\.look) private var look

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        Button(action: tile.action) {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 4) {
                    Image(systemName: tile.symbol)
                        .font(.system(size: 20))
                        .foregroundStyle(tile.selected ? look.accentText : Palette.dim)
                    Spacer(minLength: 0)
                    if tile.locked {
                        Image(systemName: homeGlyph("Lock")).font(.system(size: 12)).foregroundStyle(Palette.mute)
                            .accessibilityLabel(L("home_locked"))
                    }
                    if let count = tile.count {
                        Text("\(count)")
                            .font(.geistMono(13))
                            .foregroundStyle(tile.selected ? look.accentText : Palette.mute)
                    }
                }
                Spacer(minLength: 0)
                Text(tile.label)
                    .font(.geist(14, .semibold))
                    .foregroundStyle(Palette.text)
                    .lineLimit(2)
                    .minimumScaleFactor(0.7)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 12)
            .frame(minHeight: 88)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(shape.fill(tile.selected ? look.accent.opacity(0.14) : Palette.surface.opacity(0.8)))
            .overlay(shape.stroke(tile.selected ? look.accent.opacity(0.55) : Palette.line, lineWidth: 1))
            .contentShape(shape)
        }
        .buttonStyle(.plain)
    }
}

/// Tiles in rows of three (two with a large text size); every box in a row is as tall as the tallest.
struct HomeTileGrid: View {
    let tiles: [HomeTile]
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.horizontalSizeClass) private var sizeClass
    @Environment(\.inSidebar) private var inSidebar

    /// Three across (two with a large text size); four where there is room: a wide sheet on an iPad, not its narrow sidebar.
    private var columns: Int {
        if typeSize >= .xxLarge { return 2 }
        return sizeClass == .regular && !inSidebar ? 4 : 3
    }

    var body: some View {
        let columns = self.columns
        let rows: [[HomeTile]] = stride(from: 0, to: tiles.count, by: columns).map { start in
            Array(tiles[start..<min(start + columns, tiles.count)])
        }
        VStack(spacing: 10) {
            ForEach(rows.indices, id: \.self) { index in
                HStack(spacing: 10) {
                    ForEach(rows[index]) { tile in
                        HomeTileView(tile: tile).frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                    ForEach(0..<(columns - rows[index].count), id: \.self) { _ in
                        Color.clear.frame(maxWidth: .infinity, maxHeight: 1)
                    }
                }
                .fixedSize(horizontal: false, vertical: true)
            }
        }
        .frame(maxWidth: .infinity)
    }
}

/// Every kind a new item can be, everyday ones first, then a "Technical" group. `first` leads its group (the list being
/// looked at), `selected` is marked (the editor's current kind).
struct HomeKindGrid: View {
    let onPick: (String) -> Void
    var first: String?
    var selected: String?
    var withFiles = false

    var body: some View {
        let addable = HomeKinds.all.filter(\.addable)
        // A file item is picked from storage, not typed: offered when adding, never as an editor's kind.
        let file: [KindInfo] = withFiles ? (HomeKinds.of("document").map { [$0] } ?? []) : []
        let everyday = ordered(addable.filter { !$0.technical } + file)
        let technical = ordered(addable.filter(\.technical))
        VStack(alignment: .leading, spacing: 0) {
            HomeTileGrid(tiles: tiles(everyday))
            if !technical.isEmpty {
                SectionLabel(L("home_technical")).padding(.top, 18)
                HomeTileGrid(tiles: tiles(technical))
            }
        }
    }

    private func ordered(_ kinds: [KindInfo]) -> [KindInfo] {
        kinds.filter { $0.kind == first } + kinds.filter { $0.kind != first }
    }

    private func tiles(_ kinds: [KindInfo]) -> [HomeTile] {
        kinds.map { kind in
            HomeTile(
                key: kind.kind,
                symbol: homeGlyph(kind.glyph),
                label: kind.short.isEmpty ? kind.name : kind.short,
                selected: kind.kind == selected,
                action: { onPick(kind.kind) }
            )
        }
    }
}

/// The places in the vault as tiles, in the desktop's sidebar order: All, Favorites, Authenticator, every kind with items, the
/// protected section, the trash; then the tags as small pills.
struct HomeCategoryGrid: View {
    let items: [Item]
    let section: HomeSectionInfo
    let trashCount: Int
    let onPick: (String) -> Void
    let onNavigate: (Route) -> Void
    var selected: String?

    var body: some View {
        let tags = HomeCategory.tags(items)
        VStack(alignment: .leading, spacing: 0) {
            HomeTileGrid(tiles: tiles())
            if !tags.isEmpty {
                SectionLabel(L("home_tags")).padding(.top, 18)
                HomeFlowLayout(spacing: 8) {
                    ForEach(tags, id: \.self) { tag in
                        let category = HomeCategory.tag(tag)
                        HomeTagPill(
                            tag: tag,
                            count: count(category),
                            selected: category.caseInsensitiveCompare(selected ?? "") == .orderedSame,
                            action: { onPick(category) }
                        )
                    }
                }
            }
        }
    }

    private func tiles() -> [HomeTile] {
        let groups = HomeCategory.groups(items)
        var categories = [HomeCategory.all, HomeCategory.favorites]
        if groups.everyday.contains(HomeCategory.codes) { categories.append(HomeCategory.codes) }
        categories += groups.everyday.filter { $0 != HomeCategory.codes }
        categories += groups.technical
        var result: [HomeTile] = categories.map { category in
            HomeTile(
                key: category,
                symbol: HomeCategory.symbol(category),
                label: HomeCategory.label(category),
                count: count(category),
                selected: category == selected,
                action: { onPick(category) }
            )
        }
        if section.state != "off" {
            let locked = section.state == "locked"
            result.append(HomeTile(
                key: "section",
                symbol: locked ? homeGlyph("Lock") : "lock.open",
                label: L("home_protected"),
                count: locked ? section.lockedCount : nil,
                locked: locked,
                action: { onNavigate(.section) }
            ))
        }
        if trashCount > 0 {
            result.append(HomeTile(
                key: "trash", symbol: homeGlyph("Trash"), label: L("home_trash"), count: trashCount,
                action: { onNavigate(.trash) }
            ))
        }
        return result
    }

    private func count(_ category: String) -> Int {
        items.filter { HomeCategory.accepts(category, $0) }.count
    }
}

/// A tag as a small pill, under the category tiles.
private struct HomeTagPill: View {
    let tag: String
    let count: Int
    let selected: Bool
    let action: () -> Void
    @Environment(\.look) private var look

    var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                Image(systemName: homeGlyph("Tag")).font(.system(size: 13)).foregroundStyle(Palette.dim)
                Text(tag).font(.geist(14, .semibold)).foregroundStyle(Palette.text).lineLimit(1)
                Text("\(count)").font(.geistMono(13)).foregroundStyle(selected ? look.accentText : Palette.mute)
            }
            .padding(.leading, 12).padding(.trailing, 14).padding(.vertical, 8)
            .frame(minHeight: 40)
            .background(Capsule().fill(selected ? look.accent.opacity(0.2) : Palette.surface.opacity(0.85)))
            .overlay(Capsule().stroke(selected ? look.accent.opacity(0.6) : Palette.line, lineWidth: 1))
        }
        .buttonStyle(.plain)
    }
}

/// Lays its children out left to right and wraps to a new line when they don't fit (the tags).
struct HomeFlowLayout: Layout {
    var spacing: CGFloat = 8

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        var x: CGFloat = 0, y: CGFloat = 0, rowHeight: CGFloat = 0, widest: CGFloat = 0
        for view in subviews {
            let size = view.sizeThatFits(.unspecified)
            if x > 0, x + size.width > width {
                widest = max(widest, x - spacing)
                x = 0
                y += rowHeight + spacing
                rowHeight = 0
            }
            x += size.width + spacing
            rowHeight = max(rowHeight, size.height)
        }
        widest = max(widest, x - spacing)
        return CGSize(width: proposal.width ?? max(widest, 0), height: y + rowHeight)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX, y = bounds.minY, rowHeight: CGFloat = 0
        for view in subviews {
            let size = view.sizeThatFits(.unspecified)
            if x > bounds.minX, x + size.width > bounds.maxX {
                x = bounds.minX
                y += rowHeight + spacing
                rowHeight = 0
            }
            view.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
            x += size.width + spacing
            rowHeight = max(rowHeight, size.height)
        }
    }
}

// MARK: - Sheets

/// A sheet's title and a line under it.
struct HomeSheetTitle: View {
    let title: String
    var hint: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.kcTitle).foregroundStyle(Palette.text)
            if let hint { Text(hint).font(.kcCallout).foregroundStyle(Palette.mute) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.leading, 4)
        .padding(.bottom, 14)
    }
}

private struct HomeSheetBody<Content: View>: View {
    private let content: Content

    init(@ViewBuilder content: () -> Content) {
        self.content = content()
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) { content }
                .padding(.horizontal, 16)
                .padding(.top, 22)
                .padding(.bottom, 32)
        }
        .keycoveScreen()
        .presentationDetents([.fraction(0.7), .large])
        .presentationDragIndicator(.visible)
        .presentationBackground(Palette.background)
        .preferredColorScheme(.dark)
    }
}

/// "New item": every kind that can be added, everyday ones first, then the technical ones. `first` (the list being looked at)
/// leads, so adding to the open category is one tap away.
struct HomeAddItemSheet: View {
    var first: String?
    let onPick: (String) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        HomeSheetBody {
            HomeSheetTitle(title: L("home_new_item"), hint: L("home_new_item_hint"))
            HomeKindGrid(onPick: { kind in
                dismiss()
                onPick(kind)
            }, first: first, withFiles: true)
        }
    }
}

/// The editor's kind switcher: the same grid, the current kind marked.
struct HomeKindSheet: View {
    let selected: String
    let onPick: (String) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        HomeSheetBody {
            HomeSheetTitle(title: L("home_choose_kind"), hint: L("home_choose_kind_hint"))
            HomeKindGrid(onPick: { kind in
                dismiss()
                onPick(kind)
            }, selected: selected)
        }
    }
}

/// A list's title opens this: the home's category grid, to move to another without going back.
struct HomeCategorySheet: View {
    let items: [Item]
    let current: String
    let section: HomeSectionInfo
    let trashCount: Int
    let onPick: (String) -> Void
    let onNavigate: (Route) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        HomeSheetBody {
            HomeSheetTitle(title: L("home_categories"))
            HomeCategoryGrid(
                items: items, section: section, trashCount: trashCount,
                onPick: { category in
                    dismiss()
                    onPick(category)
                },
                onNavigate: { route in
                    dismiss()
                    onNavigate(route)
                },
                selected: current
            )
        }
    }
}
