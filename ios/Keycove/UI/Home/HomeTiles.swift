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
                        Image(systemName: homeGlyph("Lock")).font(.system(size: 12)).foregroundStyle(Palette.dim)
                            .accessibilityLabel(L("home_locked"))
                    }
                    if let count = tile.count {
                        Text("\(count)")
                            .font(.geistMono(13))
                            .foregroundStyle(tile.selected ? look.accentText : Palette.dim)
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
            .glass(shape, tint: tile.selected ? look.accent : nil)
            .overlay(shape.stroke(tile.selected ? look.accent.opacity(0.55) : Color.clear, lineWidth: 1))
            .contentShape(shape)
        }
        .buttonStyle(.plain)
    }
}

/// A place in the vault as a low, wide tile (home's categories): its icon, its name on one line, its count at the end.
/// Plain icon in the dim tone, the accent only on the chosen tile.
struct HomeCompactTileView: View {
    let tile: HomeTile
    @Environment(\.look) private var look

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 14, style: .continuous)
        Button(action: tile.action) {
            HStack(spacing: 10) {
                Image(systemName: tile.symbol)
                    .font(.system(size: 20))
                    .foregroundStyle(tile.selected ? look.accentText : Palette.dim)
                    .frame(width: 28)
                Text(tile.label)
                    .font(.geist(15, .semibold))
                    .foregroundStyle(Palette.text)
                    .lineLimit(1)
                    .minimumScaleFactor(0.85)
                    .truncationMode(.tail)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if tile.locked {
                    Image(systemName: homeGlyph("Lock")).font(.system(size: 12)).foregroundStyle(Palette.dim)
                        .accessibilityLabel(L("home_locked"))
                }
                if let count = tile.count {
                    Text("\(count)")
                        .font(.geistMono(14))
                        .foregroundStyle(tile.selected ? look.accentText : Palette.dim)
                        .fixedSize()
                }
            }
            .padding(.horizontal, 12)
            .frame(maxWidth: .infinity, minHeight: 54, maxHeight: .infinity)
            .glass(shape, tint: tile.selected ? look.accent : nil)
            .overlay(shape.strokeBorder(tile.selected ? look.accent.opacity(0.55) : Color.clear, lineWidth: 1))
            .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(tile.selected ? .isSelected : [])
    }
}

/// Tiles in rows of three (two with a large text size); every box in a row is as tall as the tallest. `compact`: the low,
/// wide tiles of home's categories, two across (three where there is room, one at the largest text sizes).
struct HomeTileGrid: View {
    let tiles: [HomeTile]
    var compact = false
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.horizontalSizeClass) private var sizeClass
    @Environment(\.inSidebar) private var inSidebar

    /// Three across (two with a large text size); four where there is room: a wide sheet on an iPad, not its narrow sidebar.
    private var columns: Int {
        let roomy = sizeClass == .regular && !inSidebar
        if compact {
            if typeSize >= .accessibility2 { return 1 }
            return roomy ? 3 : 2
        }
        if typeSize >= .xxLarge { return 2 }
        return roomy ? 4 : 3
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
                        if compact {
                            HomeCompactTileView(tile: tile).frame(maxWidth: .infinity, maxHeight: .infinity)
                        } else {
                            HomeTileView(tile: tile).frame(maxWidth: .infinity, maxHeight: .infinity)
                        }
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
    var hideTechnical = false

    var body: some View {
        let addable = HomeKinds.all.filter(\.addable)
        // A file item is picked from storage, not typed: offered when adding, never as an editor's kind.
        let file: [KindInfo] = withFiles ? (HomeKinds.of("document").map { [$0] } ?? []) : []
        let everyday = ordered(addable.filter { !$0.technical } + file)
        let technical = hideTechnical ? [] : ordered(addable.filter(\.technical))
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
    @ObservedObject private var look = Look.shared

    var body: some View {
        let tags = HomeOverview.tags(items)
        VStack(alignment: .leading, spacing: 0) {
            HomeTileGrid(tiles: tiles(), compact: true)
            if !tags.isEmpty {
                SectionLabel(L("home_tags")).padding(.top, 18)
                HomeFlow(spacing: 8) {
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
        let groups = HomeOverview.groups(items)
        var categories = [HomeCategory.all, HomeCategory.favorites]
        if groups.everyday.contains(HomeCategory.codes) { categories.append(HomeCategory.codes) }
        categories += groups.everyday.filter { $0 != HomeCategory.codes }
        // The technical kinds hide from the list when the person chose to (synced with the look).
        if !look.hideTechnical { categories += groups.technical }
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
        HomeOverview.count(category, in: items)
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
                Text("\(count)").font(.geistMono(13)).foregroundStyle(selected ? look.accentText : Palette.dim)
            }
            .padding(.leading, 12).padding(.trailing, 14).padding(.vertical, 8)
            .frame(minHeight: 40)
            .glass(Capsule(), tint: selected ? look.accent : nil)
            .overlay(Capsule().stroke(selected ? look.accent.opacity(0.6) : Color.clear, lineWidth: 1))
        }
        .buttonStyle(.plain)
    }
}

/// Lays its children out left to right and wraps to a new line when they don't fit (the tags).
struct HomeFlow<Content: View>: View {
    var spacing: CGFloat = 8
    private let content: Content

    init(spacing: CGFloat = 8, @ViewBuilder content: () -> Content) {
        self.spacing = spacing
        self.content = content()
    }

    var body: some View {
        if #available(iOS 16.0, *) {
            HomeFlowLayout(spacing: spacing) { content }
        } else {
            LegacyFlow(spacing: spacing, lineSpacing: spacing) { content }
        }
    }
}

@available(iOS 16.0, *)
private struct HomeFlowLayout: Layout {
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
            Text(title).font(.kcTitle).foregroundStyle(Palette.text).onBackdrop()
            if let hint { Text(hint).font(.kcCallout).foregroundStyle(Palette.onBackdropText).onBackdrop() }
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
        .sheetLook([.fraction(0.7), .large], indicator: true, background: Palette.background)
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
            }, first: first, withFiles: true, hideTechnical: Look.shared.hideTechnical)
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
