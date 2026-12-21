// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import UniformTypeIdentifiers
import KeycoveCore

/// The order (sorted or dragged) is shared with AutoFill, the desktop and the extension.
struct SiteScreen: View {
    let site: String
    @EnvironmentObject private var session: Session
    @EnvironmentObject private var router: Router
    @Environment(\.horizontalSizeClass) private var sizeClass
    @State private var dragOrder: [Item]?
    @State private var dragging: String?

    private var group: (name: String, logins: [Item]) {
        HomeSiteEntry.of(site: site, logins: session.all.filter { $0.site == site && !$0.trashed })
    }
    private var saved: [Item] { group.logins }
    private var logins: [Item] { dragOrder ?? saved }
    private var name: String { group.name }
    /// Reserve code room on every card when any has one, so heights match.
    private var codeSlot: Bool { saved.contains(where: \.hasTotp) }
    /// One column on a phone: side by side is too cramped. iPads get two or more.
    private var columns: [GridItem] {
        sizeClass == .regular ? [GridItem(.adaptive(minimum: 220), spacing: 12)] : [GridItem(.flexible(), spacing: 12)]
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                header
                LazyVGrid(columns: columns, spacing: 12) {
                    ForEach(logins, id: \.id) { item in
                        SiteCard(item: item, site: site, codeSlot: codeSlot, compact: sizeClass != .regular, dimmed: dragging == item.id)
                            .onDrag {
                                dragging = item.id
                                dragOrder = saved
                                return NSItemProvider(object: item.id as NSString)
                            }
                            .onDrop(of: [UTType.text], delegate: SiteDrop(target: item, order: $dragOrder, dragging: $dragging, save: save))
                    }
                }
                .animation(.snappy(duration: 0.22), value: logins.map(\.id))
                Text(L("site_drag_hint")).font(.kcCaption).foregroundStyle(Palette.onBackdropText).onBackdrop()
                    .padding(.horizontal, 4)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
        }
        .scrollThumb()
        .readableWidth()
        .keycoveScreen()
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .principal) {
                Text(name).font(.geist(17, .semibold)).foregroundStyle(Palette.text).lineLimit(1)
            }
            ToolbarItem(placement: .topBarTrailing) { sortMenu }
            // Top placement: a long account list would bury it.
            ToolbarItem(placement: .topBarTrailing) {
                Button { router.push(.newForSite(site)) } label: {
                    Image(systemName: "plus")
                }
                .accessibilityLabel(L("site_add_account"))
            }
        }
        .onChangeCompat(of: saved.isEmpty) { _, empty in
            if empty { router.pop() }
        }
    }

    private var header: some View {
        HStack(spacing: 12) {
            if let first = saved.first {
                HomeItemBadge(item: first, size: 44).frame(width: 44)
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(name).font(.geist(20, .semibold)).foregroundStyle(Palette.text).lineLimit(1)
                Text(name == site ? Lp("home_site_accounts", saved.count) : "\(site) · \(Lp("home_site_accounts", saved.count))")
                    .font(.kcCallout).foregroundStyle(Palette.onBackdropText).lineLimit(1)
            }
            .onBackdrop()
            Spacer(minLength: 0)
        }
    }

    private var sortMenu: some View {
        Menu {
            ForEach(KeycoveCore.siteSorts(), id: \.self) { key in
                Button { sort(key) } label: { Label(L(Self.sortLabel(key)), systemImage: Self.sortSymbol(key)) }
            }
        } label: {
            Label(L("site_sort"), systemImage: "arrow.up.arrow.down")
        }
        .accessibilityLabel(L("site_sort"))
    }

    private static func sortLabel(_ key: String) -> String {
        switch key {
        case "username": return "site_sort_username"
        case "recent": return "site_sort_recent"
        case "favorites": return "site_sort_favorites"
        default: return "site_sort_name"
        }
    }

    private static func sortSymbol(_ key: String) -> String {
        switch key {
        case "username": return "person"
        case "recent": return "clock"
        case "favorites": return "star"
        default: return "textformat"
        }
    }

    private func sort(_ key: String) {
        save(KeycoveCore.sortSiteItems(items: saved, sort: key))
    }

    private func save(_ order: [Item]) {
        do {
            try KeycoveCore.setSiteOrder(ids: order.map(\.id))
            Session.shared.reload(quiet: true)
        } catch {
            Toaster.shared.show(describe(error))
        }
    }
}

private struct SiteDrop: DropDelegate {
    let target: Item
    @Binding var order: [Item]?
    @Binding var dragging: String?
    let save: ([Item]) -> Void

    func dropEntered(info: DropInfo) {
        guard let dragging, dragging != target.id, var current = order,
              let from = current.firstIndex(where: { $0.id == dragging }),
              let to = current.firstIndex(where: { $0.id == target.id }) else { return }
        let moved = current.remove(at: from)
        current.insert(moved, at: to)
        order = current
    }

    func dropUpdated(info: DropInfo) -> DropProposal? { DropProposal(operation: .move) }

    func performDrop(info: DropInfo) -> Bool {
        if let order { save(order) }
        order = nil
        dragging = nil
        return true
    }
}

private struct SiteCard: View {
    let item: Item
    let site: String
    var codeSlot = false
    var compact = false
    var dimmed = false
    @EnvironmentObject private var router: Router
    @Environment(\.look) private var look

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        Group {
            if compact { compactContent } else { fullContent }
        }
        .padding(12)
        .glass(shape)
        .overlay(shape.stroke(selected ? look.accent.opacity(0.7) : Color.clear, lineWidth: 1))
        .contentShape(shape)
        .opacity(dimmed ? 0.45 : 1)
        .onTapGesture { router.push(.detail(item.id)) }
        .accessibilityAddTraits(.isButton)
    }

    private var compactContent: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top, spacing: 12) {
                HomeItemBadge(item: item, size: 40).frame(width: 40)
                VStack(alignment: .leading, spacing: 1) {
                    Text(item.title.isEmpty ? L("untitled") : item.title)
                        .font(.geist(15, .semibold)).foregroundStyle(Palette.text).lineLimit(1)
                    Text(item.subtitle.isEmpty ? "—" : item.subtitle)
                        .font(.geist(14)).foregroundStyle(Palette.dim).lineLimit(1).truncationMode(.middle)
                    if !host.isEmpty {
                        Text(host).font(.kcCaption).foregroundStyle(Palette.dim).lineLimit(1)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                favoriteButton
            }
            HStack(spacing: 8) {
                copyButton(symbol: "person.fill", what: .username)
                copyButton(symbol: "key.fill", what: .password)
            }
            if item.hasTotp {
                ZStack(alignment: .leading) {
                    Text("000 000").font(.geistMono(17)).padding(.vertical, 4).hidden()
                    HomeLiveCode(id: item.id)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Palette.ink(0.04)))
            }
        }
    }

    private var fullContent: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top, spacing: 10) {
                HomeItemBadge(item: item, size: 32).frame(width: 32)
                VStack(alignment: .leading, spacing: 1) {
                    Text(item.title.isEmpty ? L("untitled") : item.title)
                        .font(.geist(14, .semibold)).foregroundStyle(Palette.text).lineLimit(1)
                    if !host.isEmpty {
                        Text(host).font(.kcCaption).foregroundStyle(Palette.dim).lineLimit(1)
                    }
                }
                // Reserve room for the host line so cards match in height.
                .frame(maxWidth: .infinity, minHeight: 32, alignment: .topLeading)
                favoriteButton
            }
            // Full username, wrapping to two lines: what tells the cards apart.
            Text(item.subtitle.isEmpty ? "—" : item.subtitle)
                .reservingLines(2).truncationMode(.middle)
                .font(.geist(15, .medium)).foregroundStyle(Palette.text)
                .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: 8) {
                copyButton(symbol: "person.fill", what: .username)
                copyButton(symbol: "key.fill", what: .password)
            }
            if item.hasTotp || codeSlot {
                ZStack(alignment: .leading) {
                    // Holds the code's height before it arrives and on cards without one.
                    Text("000 000").font(.geistMono(17)).padding(.vertical, 6).hidden()
                    if item.hasTotp { HomeLiveCode(id: item.id) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Palette.ink(item.hasTotp ? 0.04 : 0)))
            }
        }
        .frame(maxWidth: .infinity, minHeight: 150, maxHeight: .infinity, alignment: .topLeading)
    }

    private var selected: Bool { router.regular && router.current == .detail(item.id) }

    private var host: String {
        let own = KeycoveCore.hostOf(url: item.urls.first ?? "")
        return own.isEmpty || own == site ? "" : own
    }

    private var favoriteButton: some View {
        Button { HomeActions.toggleFavorite(item) } label: {
            Image(systemName: item.favorite ? "star.fill" : "star")
                .font(.system(size: 15))
                .foregroundStyle(item.favorite ? homeFavoriteColor : Palette.dim)
                .frame(width: 30, height: 30)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(L(item.favorite ? "home_unfavorite" : "home_add_favorite"))
    }

    private func copyButton(symbol: String, what: HomeActions.Copy) -> some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        return Button { HomeActions.copy(what, of: item) } label: {
            Image(systemName: symbol).font(.system(size: 18, weight: .semibold))
                .foregroundStyle(look.accentText)
                .frame(maxWidth: .infinity, minHeight: 44)
            .background(shape.fill(look.accent.opacity(0.14)))
            .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(what == .username ? L("home_copy_username") : L("home_copy_password"))
    }
}
