import SwiftUI
import UniformTypeIdentifiers
import KeycoveCore

/// One site's logins as a grid of cards, as the desktop shows a site: each card copies its username and password in a tap,
/// shows its live one-time code, and stars on its own. The order (sorted from the menu, or a card held and dragged onto
/// another) is the site's everywhere: here, AutoFill, the desktop and the browser extension. (Android's `SiteScreen`.)
struct SiteScreen: View {
    let site: String
    @EnvironmentObject private var session: Session
    @EnvironmentObject private var router: Router
    @Environment(\.horizontalSizeClass) private var sizeClass
    /// The order while a card is being dragged; nil: the saved one.
    @State private var dragOrder: [Item]?
    @State private var dragging: String?

    private var saved: [Item] { HomeSiteEntry.ranked(session.all.filter { $0.site == site && !$0.trashed }) }
    private var logins: [Item] { dragOrder ?? saved }
    private var name: String { HomeSiteEntry.name(of: site, logins: saved) }
    /// When one login of the site has a code, every card keeps room for one, so the cards stay the same height.
    private var codeSlot: Bool { saved.contains(where: \.hasTotp) }
    /// One card per row on a phone: side by side the username and buttons are too cramped to read. An iPad, with
    /// room to spare, keeps two or more.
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
            // At the top, within reach: a long list of accounts would bury it at the bottom.
            ToolbarItem(placement: .topBarTrailing) {
                Button { router.push(.newForSite(site)) } label: {
                    Image(systemName: "plus")
                }
                .accessibilityLabel(L("site_add_account"))
            }
        }
        .onChangeCompat(of: saved.isEmpty) { _, empty in
            // The last login moved to the trash: nothing left to show.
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
            Button { sort(.name) } label: { Label(L("site_sort_name"), systemImage: "textformat") }
            Button { sort(.username) } label: { Label(L("site_sort_username"), systemImage: "person") }
            Button { sort(.recent) } label: { Label(L("site_sort_recent"), systemImage: "clock") }
            Button { sort(.favorites) } label: { Label(L("site_sort_favorites"), systemImage: "star") }
        } label: {
            Label(L("site_sort"), systemImage: "arrow.up.arrow.down")
        }
        .accessibilityLabel(L("site_sort"))
    }

    enum Sort { case name, username, recent, favorites }

    /// Puts the logins in order once; dragging fine-tunes it from there.
    private func sort(_ by: Sort) {
        let key: (String) -> String = { $0.lowercased() }
        let recent: (Item) -> Int64 = { $0.usedAt != 0 ? $0.usedAt : $0.updatedAt }
        let order: [Item]
        switch by {
        case .name:
            order = saved.sorted { (key($0.title), key($0.subtitle)) < (key($1.title), key($1.subtitle)) }
        case .username:
            order = saved.sorted { key($0.subtitle) < key($1.subtitle) }
        case .recent:
            order = saved.sorted { recent($0) > recent($1) }
        case .favorites:
            // Stable: the favorites first, each part as it was.
            order = saved.filter(\.favorite) + saved.filter { !$0.favorite }
        }
        save(order)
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

/// A card dragged over another takes its place; dropping keeps the order.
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

/// One login of a site: who it is, a star, the username and password a tap away, and the live code when it has one.
private struct SiteCard: View {
    let item: Item
    let site: String
    var codeSlot = false
    /// Full width (a phone's one column): everything on one line, as tall as its content.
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

    /// Full width: the title, the username and the sub-host each get their own line so none is clipped,
    /// and the copy buttons sit under them. No reserved lines or a fixed height — as tall as its content.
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
                .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Color.white.opacity(0.04)))
            }
        }
    }

    /// The tall card for a roomy multi-column layout (an iPad).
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
                // Room for the host line, so a card with one is no taller than one without.
                .frame(maxWidth: .infinity, minHeight: 32, alignment: .topLeading)
                favoriteButton
            }
            // The whole username, on two lines when it is long: the reason to tell the cards apart.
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
                    // The code's height, held before the first code arrives and on cards without one.
                    Text("000 000").font(.geistMono(17)).padding(.vertical, 6).hidden()
                    if item.hasTotp { HomeLiveCode(id: item.id) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Color.white.opacity(item.hasTotp ? 0.04 : 0)))
            }
        }
        .frame(maxWidth: .infinity, minHeight: 150, maxHeight: .infinity, alignment: .topLeading)
    }

    private var selected: Bool { router.regular && router.current == .detail(item.id) }

    /// The login's own host, when it isn't the site itself.
    private var host: String {
        let own = item.homeHost.lowercased()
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

    /// A copy button with only its glyph, big enough to hit without looking: a person for the username, a key for the password.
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
