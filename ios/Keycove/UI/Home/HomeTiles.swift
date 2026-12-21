// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import KeycoveCore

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

/// Quiet on purpose: one tone for every icon, the accent only on the chosen box.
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

struct HomeTileGrid: View {
    let tiles: [HomeTile]
    var compact = false
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.horizontalSizeClass) private var sizeClass
    @Environment(\.inSidebar) private var inSidebar

    /// Four with room: a wide iPad sheet, not its narrow sidebar.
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

struct HomeKindGrid: View {
    let onPick: (String) -> Void
    var first: String?
    var selected: String?
    var withFiles = false
    var hiding = false

    var body: some View {
        let look = Look.shared
        let shown: (String) -> Bool = { kind in !hiding || kind == first || !look.hidesKind(kind) }
        let addable = HomeKinds.all.filter { $0.addable && shown($0.kind) }
        // Files are picked from storage: offered when adding, never as an editor kind.
        let file: [KindInfo] = withFiles && shown("document") ? (HomeKinds.of("document").map { [$0] } ?? []) : []
        let everyday = ordered(addable.filter { !$0.technical } + file)
        let technical = ordered(addable.filter(\.technical))
        VStack(alignment: .leading, spacing: 0) {
            if let label = KindCard.text("home_everyday") {
                SectionLabel(label).padding(.bottom, 6)
            }
            KindCardGrid(kinds: everyday, selected: selected, onPick: onPick)
            if !technical.isEmpty {
                SectionLabel(L("home_technical")).padding(.top, 18).padding(.bottom, 6)
                KindCardGrid(kinds: technical, selected: selected, onPick: onPick)
            }
        }
    }

    private func ordered(_ kinds: [KindInfo]) -> [KindInfo] {
        kinds.filter { $0.kind == first } + kinds.filter { $0.kind != first }
    }
}

struct KindCardGrid: View {
    let kinds: [KindInfo]
    var selected: String?
    let onPick: (String) -> Void
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let minimum: CGFloat = typeSize >= .accessibility1 ? 300 : 160
        LazyVGrid(columns: [GridItem(.adaptive(minimum: minimum), spacing: 10)], spacing: 10) {
            ForEach(kinds, id: \.kind) { kind in
                KindCard(kind: kind, selected: kind.kind == selected) { onPick(kind.kind) }
            }
        }
        .frame(maxWidth: .infinity)
    }
}

struct KindCard: View {
    let kind: KindInfo
    var selected = false
    let action: () -> Void
    @Environment(\.look) private var look

    /// Named like the desktop's `assets/illustrations`.
    static func illustration(_ kind: String) -> String {
        "illustration_" + (kind == "authenticator" ? "otp" : kind)
    }

    /// nil instead of the key when this build lacks the string.
    static func text(_ key: String) -> String? {
        let value = L(key)
        return value.isEmpty || value == key ? nil : value
    }

    private var name: String {
        let label = kind.short.isEmpty ? kind.name : kind.short
        return label.uppercased(with: Locale(identifier: Bundle.main.preferredLocalizations.first ?? "en"))
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        let blurb = KindCard.text("kind_blurb_\(kind.kind)")
        Button(action: action) {
            VStack(alignment: .leading, spacing: 3) {
                Text(name)
                    .font(.geist(15, .bold, relativeTo: .headline))
                    .foregroundStyle(Palette.text)
                    .lineLimit(1)
                    .minimumScaleFactor(0.65)
                if let blurb {
                    Text(blurb)
                        .font(.geist(11, relativeTo: .caption2))
                        .foregroundStyle(Palette.mute)
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)
                }
            }
            // Clears the icon column (46 + 14 margin + gap).
            .padding(.leading, 14)
            .padding(.trailing, 14 + 46 + 10)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, minHeight: 92, alignment: .bottomLeading)
            .overlay(alignment: .trailing) {
                Image(KindCard.illustration(kind.kind))
                    .renderingMode(.template)
                    .resizable()
                    .scaledToFit()
                    .frame(width: 46, height: 46)
                    .foregroundColor(look.accentText)
                    .padding(.trailing, 14)
                    .accessibilityHidden(true)
            }
            .overlay(alignment: .topTrailing) {
                if selected {
                    Image(systemName: "checkmark.circle.fill")
                        .font(.system(size: 15, weight: .semibold))
                        .foregroundStyle(look.accentText)
                        .padding(.trailing, 8)
                        .padding(.top, 8)
                }
            }
            .background(
                shape.fill(LinearGradient(
                    stops: [
                        .init(color: look.accent.opacity(0), location: 0.5),
                        .init(color: look.accent.opacity(selected ? 0.24 : 0.15), location: 1),
                    ],
                    startPoint: .leading,
                    endPoint: .trailing
                ))
            )
            .glass(shape, tint: selected ? look.accent : nil)
            .overlay(shape.strokeBorder(selected ? look.accent.opacity(0.85) : Color.clear, lineWidth: 1.5))
            .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

/// Desktop sidebar order: All, Favorites, Authenticator, kinds, protected section, archive, trash, tags.
struct HomeCategoryGrid: View {
    let items: [Item]
    let section: HomeSectionInfo
    let trashCount: Int
    var archiveCount = 0
    let onPick: (String) -> Void
    let onNavigate: (Route) -> Void
    var selected: String?
    @ObservedObject private var look = Look.shared
    @ObservedObject private var tagIcons = HomeTagIcons.shared
    @AppStorage(HomeEmptyKinds.key, store: Shared.defaults) private var hideEmpty = true
    @State private var creating: String?
    @State private var made: String?

    var body: some View {
        let tags = HomeOverview.tags(items)
        VStack(alignment: .leading, spacing: 0) {
            HomeTileGrid(tiles: tiles(), compact: true)
            // Shown with no tags so the first one can be made.
            HomeTagsHeader { creating = "" }
                .padding(.top, 12)
            if !tags.isEmpty {
                HomeTagTree(nodes: tags, selected: selected, onPick: onPick, onNew: { creating = $0 })
            }
        }
        .sheet(
            isPresented: Binding(get: { creating != nil }, set: { if !$0 { creating = nil } }),
            onDismiss: openMade
        ) {
            if let start = creating {
                HomeNewTagSheet(start: start) { path in
                    made = path
                    HomeTagIcons.shared.changed()
                    Session.shared.reload()
                }
            }
        }
    }

    /// Opening a list while the sheet closes would be lost.
    private func openMade() {
        guard let path = made else { return }
        made = nil
        onPick(HomeCategory.tag(path))
    }

    private func tiles() -> [HomeTile] {
        let groups = hideEmpty ? HomeOverview.groups(items) : HomeEmptyKinds.order
        var categories = [HomeCategory.all, HomeCategory.favorites]
        if groups.everyday.contains(HomeCategory.codes) { categories.append(HomeCategory.codes) }
        categories += groups.everyday.filter { $0 != HomeCategory.codes }
        categories += groups.technical
        categories = categories.filter { category in HomeCategory.kindOf(category).map { !look.hidesKind($0) } ?? true }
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
        if archiveCount > 0 {
            result.append(HomeTile(
                key: "archive", symbol: "archivebox", label: L("archive"), count: archiveCount,
                action: { onNavigate(.archive) }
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

// MARK: - Sheets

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
        .preferredColorScheme(Palette.scheme)
    }
}

/// `first` (the list being viewed) leads, so adding to it is one tap away.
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
            }, first: first, withFiles: true, hiding: true)
        }
    }
}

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

struct HomeCategorySheet: View {
    let items: [Item]
    let current: String
    let section: HomeSectionInfo
    let trashCount: Int
    var archiveCount = 0
    let onPick: (String) -> Void
    let onNavigate: (Route) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        HomeSheetBody {
            HomeSheetTitle(title: L("home_categories"))
            HomeCategoryGrid(
                items: items, section: section, trashCount: trashCount, archiveCount: archiveCount,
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
