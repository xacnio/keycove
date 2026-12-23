// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import UIKit
import KeycoveCore

struct HomeRowButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .background(
                RoundedRectangle(cornerRadius: homeRowRadius, style: .continuous)
                    .fill(Palette.ink(configuration.isPressed ? 0.08 : 0))
            )
    }
}

private struct HomeSelectedKey: EnvironmentKey {
    static let defaultValue: Route? = nil
}

extension EnvironmentValues {
    /// nil on a phone. A value, not the router, so rows don't redraw on every push.
    var homeSelected: Route? {
        get { self[HomeSelectedKey.self] }
        set { self[HomeSelectedKey.self] = newValue }
    }
}

private struct HomeRenewalsKey: EnvironmentKey {
    static let defaultValue: [String: String] = [:]
}

extension EnvironmentValues {
    var homeRenewals: [String: String] {
        get { self[HomeRenewalsKey.self] }
        set { self[HomeRenewalsKey.self] = newValue }
    }
}

private struct HomeSelection: ViewModifier {
    @EnvironmentObject private var router: Router
    @ObservedObject private var places = HomePlaces.shared

    func body(content: Content) -> some View {
        content
            .environment(\.homeSelected, router.regular ? router.current : nil)
            .environment(\.homeRenewals, places.renewals)
    }
}

extension View {
    func homeSelection() -> some View {
        modifier(HomeSelection())
    }
}

extension Router {
    /// Logins open inside their site's grid so Back shows sibling accounts, as on the desktop.
    /// Archived logins open alone: the site grid excludes the archive.
    func openItem(_ item: Item, inSidebar: Bool) {
        let site = (item.kind == "login" && !item.archived ? item.site : nil).flatMap { $0.isEmpty ? nil : $0 }
        if inSidebar {
            if let site { open(.site(site)); push(.detail(item.id)) } else { open(.detail(item.id)) }
        } else {
            if let site, current != .site(site) { push(.site(site)) }
            push(.detail(item.id))
        }
    }
}

let homeRowRadius: CGFloat = 14
let homeRowGap: CGFloat = 6

extension View {
    /// Not clipped: a clip is a per-row mask for Core Animation; the pressed state is cut to the card.
    func homeRowCard(tint: Color? = nil) -> some View {
        glass(RoundedRectangle(cornerRadius: homeRowRadius, style: .continuous), tint: tint)
    }

    /// Long-press preview and drag image cut to the card: the clear row around it showed as black bars.
    func homeRowPreviewShape() -> some View {
        contentShape([.contextMenuPreview, .dragPreview], RoundedRectangle(cornerRadius: homeRowRadius, style: .continuous))
    }

    func homeRowInsets(leading: CGFloat = 8) -> some View {
        listRowInsets(EdgeInsets(top: homeRowGap / 2, leading: leading, bottom: homeRowGap / 2, trailing: 8))
    }
}

struct HomeItemRow<Trailing: View>: View {
    let item: Item
    var subtitle: String?
    let onOpen: () -> Void
    private let trailing: Trailing
    @Environment(\.homeSelected) private var selection
    @Environment(\.homeRenewals) private var renewals
    @Environment(\.look) private var look

    init(item: Item, subtitle: String? = nil, onOpen: @escaping () -> Void, @ViewBuilder trailing: () -> Trailing) {
        self.item = item
        self.subtitle = subtitle
        self.onOpen = onOpen
        self.trailing = trailing()
    }

    var body: some View {
        HStack(spacing: 4) {
            Button(action: onOpen) {
                HStack(spacing: 14) {
                    // Same square badge for all, so titles line up.
                    HomeItemBadge(item: item, size: 40)
                        .frame(width: 40)
                    VStack(alignment: .leading, spacing: 2) {
                        titleLine
                        secondLine
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 9)
                .contentShape(Rectangle())
            }
            .buttonStyle(HomeRowButtonStyle())
            trailing
        }
        .homeRowCard(tint: selected ? look.accent : nil)
    }

    private var selected: Bool { selection == .detail(item.id) }

    private var titleLine: some View {
        HStack(spacing: 6) {
            Text(item.title.isEmpty ? L("untitled") : item.title)
                .font(.geist(16, .semibold))
                .foregroundStyle(Palette.text)
                .lineLimit(1)
            if item.favorite {
                Image(systemName: "star.fill").font(.system(size: 12)).foregroundStyle(homeFavoriteColor)
                    .accessibilityLabel(L("favorite"))
            }
            if item.hasTotp {
                HomeTotpMark()
            }
            if item.renewEveryDays != nil, let state = renewals[item.id] {
                HomeRenewalMark(state: state)
            }
            HomeExpiryTag(expiry: item.expiry)
            Spacer(minLength: 0)
        }
    }

    @ViewBuilder private var secondLine: some View {
        let second = subtitle ?? (item.subtitle.isEmpty ? KeycoveCore.hostOf(url: item.urls.first ?? "") : item.subtitle)
        if let card = item.card, subtitle == nil {
            HStack(spacing: 6) {
                if !second.isEmpty {
                    Text(second).font(.kcCallout).foregroundStyle(Palette.dim).lineLimit(1)
                }
                HomeCardChip(card: card)
            }
            .padding(.top, 2)
        } else if !second.isEmpty {
            Text(second).font(.kcCallout).foregroundStyle(Palette.dim).lineLimit(1)
        } else if let kind = HomeKinds.of(item.kind) {
            Text(kind.name).font(.kcCallout).foregroundStyle(Palette.dim).lineLimit(1)
        }
    }
}

extension HomeItemRow where Trailing == EmptyView {
    init(item: Item, subtitle: String? = nil, onOpen: @escaping () -> Void) {
        self.init(item: item, subtitle: subtitle, onOpen: onOpen) { EmptyView() }
    }
}

private struct HomeTotpMark: View {
    @Environment(\.look) private var look

    var body: some View {
        Image(systemName: "clock").font(.system(size: 12)).foregroundStyle(look.accentText)
            .accessibilityLabel(L("one_time_code"))
    }
}

private struct HomeRenewalMark: View {
    let state: String

    var body: some View {
        Image(systemName: "clock.badge.exclamationmark")
            .font(.system(size: 12))
            .foregroundStyle(state == "due" ? Palette.danger : Palette.warn)
            .accessibilityLabel(L(state == "due" ? "renewal_due" : "renewal"))
    }
}

/// While choosing, a tap chooses.
struct HomeListRow: View {
    let item: Item
    var codes = false
    var subtitle: String?
    var nested = false
    let onTrash: (Item) -> Void
    @Environment(\.inSidebar) private var inSidebar
    @Environment(\.homeChoice) private var choice
    @Environment(\.homeArrange) private var arrange
    @State private var tagging = false

    var body: some View {
        // From the iPad sidebar items open in the detail; from a list inside it, on top of that list.
        HomeItemRow(item: item, subtitle: subtitle, onOpen: { [inSidebar, choice] in
            if let choice, choice.active {
                choice.toggle([item.id])
            } else {
                Router.shared?.openItem(item, inSidebar: inSidebar)
            }
        }) {
            if codes && item.hasTotp { HomeLiveCode(id: item.id) }
            if let choice { HomeChoiceCheck(choice: choice, ids: [item.id]) }
        }
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .homeRowInsets(leading: nested ? 30 : 8)
        .homeRowPreviewShape()
        // No swipe actions: scrolling long lists triggered them by mistake.
        .contextMenu {
            let info = HomeKinds.of(item.kind)
            if info?.usesUsername == true {
                Button { HomeActions.copy(.username, of: item) } label: { Label(L("home_copy_username"), systemImage: "person") }
            }
            if info?.usesPassword == true {
                Button { HomeActions.copy(.password, of: item) } label: { Label(L("home_copy_password"), systemImage: "key") }
            }
            if item.hasTotp {
                Button { HomeActions.copy(.code, of: item) } label: { Label(L("home_copy_code"), systemImage: "clock") }
            }
            Button {
                HomeActions.toggleFavorite(item)
            } label: {
                Label(L(item.favorite ? "home_unfavorite" : "home_add_favorite"), systemImage: item.favorite ? "star.slash" : "star")
            }
            Button {
                tagging = true
            } label: {
                Label(L("item_add_tag"), systemImage: "tag")
            }
            Button {
                HomeActions.setArchived(item, !item.archived)
            } label: {
                Label(L(item.archived ? "unarchive_action" : "archive_action"), systemImage: item.archived ? "tray.and.arrow.up" : "archivebox")
            }
            if let choice {
                Button {
                    choice.start(with: [item.id])
                } label: {
                    Label(L("select"), systemImage: "checkmark.circle")
                }
            }
            if let arrange {
                Button(action: arrange) {
                    Label(L("home_arrange"), systemImage: "arrow.up.arrow.down")
                }
            }
            Button(role: .destructive) {
                onTrash(item)
            } label: {
                Label(L("move_to_trash"), systemImage: "trash")
            }
        }
        .sheet(isPresented: $tagging) {
            HomeTagNameSheet(
                title: L("bulk_pick_tag"),
                start: "",
                button: L("tag_add"),
                suggestions: HomeOverview.tags(Session.shared.all).map(\.path)
            ) { tag in
                HomeActions.addTag(tag, to: [item.id])
            }
        }
    }
}

struct HomeLiveCode: View {
    let id: String

    var body: some View {
        TotpTicker(id: id) { code in
            if let code { content(code) } else { Color.clear.frame(width: 1, height: 1) }
        }
    }

    private func content(_ current: TotpCode) -> some View {
        let low = current.remaining <= 5
        let spaced = KeycoveCore.groupCode(code: current.code)
        return Button {
            Clipboard.copy(current.code, secret: true)
            Session.shared.recordUse(id)
        } label: {
            HStack(spacing: 8) {
                Text(spaced)
                    .font(.geistMono(17))
                    .foregroundStyle(low ? Palette.danger : Palette.text)
                CountdownRing(period: current.period, low: low, size: 18)
                Image(systemName: "doc.on.doc").font(.system(size: 12)).foregroundStyle(Palette.dim)
            }
            .padding(.horizontal, 8).padding(.vertical, 6)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(L("one_time_code"))
    }
}

/// EXPIRED / EXPIRING for cards and certificates; nothing while valid.
struct HomeExpiryTag: View {
    let expiry: String?

    var body: some View {
        if let spec {
            Text(spec.0)
                .font(.geistMono(9))
                .foregroundStyle(spec.1)
                .padding(.horizontal, 5).padding(.vertical, 1)
                .background(RoundedRectangle(cornerRadius: 4, style: .continuous).fill(spec.1.opacity(0.14)))
        }
    }

    private var spec: (String, Color)? {
        switch expiry {
        case "expired": return (L("home_badge_expired"), Palette.danger)
        case "soon": return (L("home_badge_expiring"), Palette.warn)
        default: return nil
        }
    }
}

struct HomeCardChip: View {
    let card: CardSummary

    var body: some View {
        // Canonical spelling ("American Express", "Mir") regardless of what was stored.
        let network = card.network.map { KeycoveCore.cardNetworkName(network: $0) }
        let words = [card.issuer, network].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
        if !words.isEmpty {
            let base = Color(rgb: card.colors.base)
            Text(words)
                .font(.geist(11))
                .foregroundStyle(Palette.text)
                .lineLimit(1)
                .padding(.horizontal, 6).padding(.vertical, 1)
                .background(RoundedRectangle(cornerRadius: 5, style: .continuous).fill(base.opacity(0.28)))
                .overlay(RoundedRectangle(cornerRadius: 5, style: .continuous).stroke(base.opacity(0.5), lineWidth: 1))
        }
    }
}

// MARK: - The item's picture

/// Always square: bank tile, site icon, kind glyph or letter. Undecoded icons decode off the main
/// thread (kind tile meanwhile); `Session.reload` pre-decodes them.
struct HomeItemBadge: View {
    let item: Item
    var size: CGFloat = 40
    @State private var loaded: HomeSiteIcon?

    var body: some View {
        if item.kind != "card", let key = HomeSiteIcons.key(item) {
            if let icon = (loaded?.key == key ? loaded : nil) ?? HomeSiteIcons.cached(key) {
                siteTile(icon)
            } else {
                ItemBadge(item: item, size: size)
                    .task(id: key) { loaded = await HomeSiteIcons.load(item) }
            }
        } else {
            ItemBadge(item: item, size: size)
        }
    }

    @ViewBuilder
    private func siteTile(_ icon: HomeSiteIcon) -> some View {
        let shape = RoundedRectangle(cornerRadius: size * 0.25, style: .continuous)
        switch icon.look {
        case .full:
            // Corners cut at decode time: no per-row mask.
            Image(uiImage: icon.image).resizable()
                .frame(width: size, height: size)
        case .light, .inset:
            Image(uiImage: icon.image).resizable().scaledToFit()
                .frame(width: size * 0.66, height: size * 0.66)
                .frame(width: size, height: size)
                .background(shape.fill(icon.look == .light ? Color(rgb: 0xE4E4E7) : Palette.raised))
        }
    }
}

enum HomeSiteIconLook {
    case inset, light, full

    /// Core rule (`siteIconLook`): opaque squares fill, dark see-through logos get a light tile.
    init(key: String) {
        switch key {
        case "full": self = .full
        case "light": self = .light
        default: self = .inset
        }
    }
}

final class HomeSiteIcon {
    let key: String
    let image: UIImage
    let look: HomeSiteIconLook

    init(key: String, image: UIImage, look: HomeSiteIconLook) {
        self.key = key
        self.image = image
        self.look = look
    }
}

/// Decoded site icons by item and change. Decoding runs off the main thread so drawing costs nothing.
enum HomeSiteIcons {
    private static let cache: NSCache<NSString, HomeSiteIcon> = {
        let cache = NSCache<NSString, HomeSiteIcon>()
        cache.countLimit = 3000
        return cache
    }()
    private static let lock = NSLock()
    private static var failed = Set<String>()
    private static let queue = DispatchQueue(label: "dev.xacnio.keycove.icons", qos: .userInitiated)
    private static let ahead = DispatchQueue(label: "dev.xacnio.keycove.icons.ahead", qos: .utility)
    /// Largest drawn size (52 pt at 3×).
    private static let maxPixels = 160

    /// Id and last change (plus icon length, in case it changed without one); nil without an icon.
    static func key(_ item: Item) -> String? {
        guard let icon = item.icon, !icon.isEmpty else { return nil }
        return "\(item.id)|\(item.updatedAt)|\(icon.utf8.count)"
    }

    static func cached(_ key: String) -> HomeSiteIcon? {
        cache.object(forKey: key as NSString)
    }

    static func load(_ item: Item) async -> HomeSiteIcon? {
        guard let key = key(item), let encoded = item.icon else { return nil }
        if let found = cached(key) { return found }
        return await withCheckedContinuation { continuation in
            queue.async { continuation.resume(returning: decode(key: key, base64: encoded)) }
        }
    }

    static func prepare(_ items: [Item]) {
        let wanted = items.compactMap { item -> (String, String)? in
            guard item.kind != "card", let key = key(item), let icon = item.icon, cached(key) == nil else { return nil }
            return (key, icon)
        }
        guard !wanted.isEmpty else { return }
        ahead.async {
            for (key, icon) in wanted { _ = decode(key: key, base64: icon) }
        }
    }

    private static func decode(key: String, base64: String) -> HomeSiteIcon? {
        if let found = cached(key) { return found }
        lock.lock()
        let known = failed.contains(key)
        lock.unlock()
        if known { return nil }
        let trimmed = base64.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let data = Data(base64Encoded: trimmed, options: .ignoreUnknownCharacters),
              let image = decodedImage(data) else {
            lock.lock()
            failed.insert(key)
            lock.unlock()
            return nil
        }
        let look = HomeSiteIconLook(key: KeycoveCore.siteIconLook(icon: trimmed))
        let icon = HomeSiteIcon(key: key, image: look == .full ? rounded(image) : UIImage(cgImage: image), look: look)
        cache.setObject(icon, forKey: key as NSString)
        return icon
    }

    /// Forces decoding now (not on first draw on main), capped at the largest drawn size.
    private static func decodedImage(_ data: Data) -> CGImage? {
        guard let source = CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary) else { return nil }
        let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any]
        let width = properties?[kCGImagePropertyPixelWidth] as? Int ?? 0
        let height = properties?[kCGImagePropertyPixelHeight] as? Int ?? 0
        if max(width, height) > maxPixels {
            let options: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: maxPixels,
                kCGImageSourceShouldCacheImmediately: true,
            ]
            return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
        }
        return CGImageSourceCreateImageAtIndex(source, 0, [kCGImageSourceShouldCacheImmediately: true] as CFDictionary)
    }

    /// Corners (a quarter of the side) cut once here instead of clipping on screen.
    private static func rounded(_ image: CGImage) -> UIImage {
        let side = CGFloat(max(image.width, image.height))
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = false
        let rect = CGRect(x: 0, y: 0, width: side, height: side)
        return UIGraphicsImageRenderer(size: rect.size, format: format).image { context in
            UIBezierPath(roundedRect: rect, cornerRadius: side * 0.25).addClip()
            context.cgContext.interpolationQuality = .high
            UIImage(cgImage: image).draw(in: rect)
        }
    }
}

// MARK: - List pieces

struct HomeListHeader: View {
    let label: String
    let count: Int
    @Binding var sort: String
    var options: [String] = HomeCategory.sorts
    /// Without one, a pick becomes the global sort (`HomeCategory.sort`).
    var onPick: ((String) -> Void)?

    var body: some View {
        HStack(spacing: 8) {
            Text(label).font(.geist(16, .semibold)).foregroundStyle(Palette.text).lineLimit(1).onBackdrop()
            Text("\(count)").font(.geistMono(13)).foregroundStyle(Palette.onBackdropText).onBackdrop()
            Spacer()
            Menu {
                ForEach(options, id: \.self) { option in
                    Button {
                        sort = option
                        if let onPick {
                            onPick(option)
                        } else {
                            HomeCategory.sort = option
                        }
                    } label: {
                        if option == sort {
                            Label(homeSortLabel(option), systemImage: "checkmark")
                        } else {
                            Text(homeSortLabel(option))
                        }
                    }
                }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: "arrow.up.arrow.down").font(.system(size: 12)).foregroundStyle(Palette.dim)
                    Text(homeSortLabel(sort)).font(.kcLabel).foregroundStyle(Palette.text)
                }
                .padding(.horizontal, 12).padding(.vertical, 7)
                .glass(Capsule())
                .padding(.vertical, 4)
            }
        }
        .padding(.horizontal, 12)
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets(top: 4, leading: 8, bottom: 0, trailing: 8))
    }
}

struct HomeListHeading: View {
    let name: String
    let count: Int

    var body: some View {
        HStack(spacing: 6) {
            Text(name.uppercased()).font(.kcLabel).tracking(1).foregroundStyle(Palette.onBackdropText)
            Text("\(count)").font(.geistMono(11)).foregroundStyle(Palette.onBackdropText.opacity(0.75))
        }
        .onBackdrop()
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.leading, 12).padding(.top, 14).padding(.bottom, 4)
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets(top: 0, leading: 8, bottom: 0, trailing: 8))
    }
}

struct HomeLockedNote: View {
    let count: Int
    let action: () -> Void
    @Environment(\.look) private var look

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: homeGlyph("Lock")).font(.system(size: 14)).foregroundStyle(Palette.dim)
                Text(Lp("home_locked_note", count)).font(.kcCallout).foregroundStyle(Palette.dim)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Text(L("home_unlock")).font(.kcButton).foregroundStyle(look.accentText)
            }
            .padding(.horizontal, 14).padding(.vertical, 12)
            .glass(shape)
            .contentShape(shape)
        }
        .buttonStyle(.plain)
        .padding(.horizontal, 4)
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets(top: 8, leading: 8, bottom: 8, trailing: 8))
    }
}

struct HomeEmptyList: View {
    let vaultEmpty: Bool
    let searching: Bool
    @Environment(\.look) private var look

    var body: some View {
        VStack(spacing: 0) {
            Image(systemName: searching ? "magnifyingglass" : "lock")
                .font(.system(size: 22))
                .foregroundStyle(look.accentText)
                .frame(width: 56, height: 56)
                .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(look.accent.opacity(0.16)))
            Text(L(searching ? "no_results" : (vaultEmpty ? "no_items" : "nothing_here")))
                .font(.kcHeadline).foregroundStyle(Palette.text).padding(.top, 14)
            Text(L(searching ? "try_another_word" : "home_add_with_plus"))
                .font(.kcCallout).foregroundStyle(Palette.dim).padding(.top, 4)
                .multilineTextAlignment(.center)
        }
        .padding(.horizontal, 20).padding(.vertical, 24)
        .frame(maxWidth: .infinity)
        .glass(RoundedRectangle(cornerRadius: cardRadius, style: .continuous))
        .padding(.horizontal, 4)
        .padding(.top, vaultEmpty && !searching ? 24 : 48)
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
    }
}

// MARK: - Overlays

/// iPad only, where the floating bar is hidden.
struct HomeAddButton: View {
    var shortcut = false
    let action: () -> Void
    @Environment(\.look) private var look

    var body: some View {
        Button(action: action) {
            Image(systemName: "plus")
                .font(.system(size: 22, weight: .semibold))
                .foregroundStyle(.white)
                .frame(width: 58, height: 58)
                .background(RoundedRectangle(cornerRadius: 18, style: .continuous).fill(look.accent))
                .shapeShadow(.rounded(18, continuous: true), opacity: 0.35, radius: 8, y: 4)
        }
        .buttonStyle(.plain)
        .keyboardShortcut(ifAny: shortcut ? KeyboardShortcut("n", modifiers: .command) : nil)
        .padding(20)
        .accessibilityLabel(L("home_new_item"))
    }
}

enum HomeNavTab: Hashable {
    case vault, search, generator, settings
}

/// Phones only (an iPad has the sidebar). Liquid Glass on iOS 26, blurred material before.
/// Slides away while the list scrolls down (`BarScroll`); `list` changes when that list is replaced.
struct HomeNavBar: View {
    let selected: HomeNavTab
    var list: AnyHashable = 0
    var shortcuts = false
    let onVault: () -> Void
    let onSearch: () -> Void
    let onAdd: () -> Void
    @EnvironmentObject private var router: Router
    @Environment(\.look) private var look
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var keyboard = false
    @State private var away = false
    @State private var taps = 0

    /// Past the home indicator and the shadow.
    private static let below: CGFloat = 150
    static let inset: CGFloat = 96

    var body: some View {
        bar
            .padding(.bottom, 12)
            .opacity(keyboard ? 0 : 1)
            .offset(y: keyboard ? 40 : 0)
            .allowsHitTesting(!keyboard)
            .accessibilityHidden(keyboard)
            .animation(.easeOut(duration: 0.2), value: keyboard)
            .offset(y: away ? Self.below : 0)
            .animation(reduceMotion ? nil : .easeInOut(duration: 0.26), value: away)
            .accessibilityHidden(away)
            .background { BarScroll(list: list, away: $away).frame(width: 1, height: 1) }
            // Stay put instead of riding on the keyboard.
            .ignoresSafeArea(.keyboard)
            .selectionFeedback(trigger: taps)
            .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillShowNotification)) { _ in keyboard = true }
            .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in keyboard = false }
    }

    private var bar: some View {
        HStack(spacing: 2) {
            tab(.vault, "square.grid.2x2", L("nav_home"), onVault)
            tab(.search, "magnifyingglass", L("nav_search"), onSearch)
            Button {
                taps += 1
                onAdd()
            } label: {
                Image(systemName: "plus")
                    .font(.system(size: 20, weight: .semibold))
                    .foregroundStyle(.white)
                    .frame(width: 48, height: 48)
                    .background(Circle().fill(look.accent))
                    .shapeShadow(.capsule, color: look.accent, opacity: 0.45, radius: 8, y: 2)
                    .contentShape(Circle())
            }
            .buttonStyle(.plain)
            .keyboardShortcut(ifAny: shortcuts ? KeyboardShortcut("n", modifiers: .command) : nil)
            .padding(.horizontal, 6)
            .accessibilityLabel(L("home_new_item"))
            tab(.generator, "wand.and.stars", L("nav_generator")) { router.openTab(.generator) }
            tab(.settings, "gearshape", L("settings")) { router.openTab(.settings) }
                .keyboardShortcut(ifAny: shortcuts ? KeyboardShortcut(",", modifiers: .command) : nil)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .glass(Capsule(), floating: true)
        .shapeShadow(.capsule, opacity: 0.35, radius: 16, y: 6)
    }

    private func tab(_ tab: HomeNavTab, _ symbol: String, _ label: String, _ action: @escaping () -> Void) -> some View {
        let on = tab == selected
        return Button {
            taps += 1
            action()
        } label: {
            VStack(spacing: 3) {
                Image(systemName: symbol)
                    .font(.system(size: 18, weight: on ? .semibold : .regular))
                    .frame(height: 22)
                Text(label)
                    .font(.geist(10, .medium))
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
            }
            .foregroundStyle(on ? look.accentText : Palette.dim)
            .frame(width: 58, height: 48)
            .background {
                if on { Capsule().fill(look.accent.opacity(0.18)) }
            }
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// Bar on a tab screen (generator, settings) so it stays put between tabs. Phones only.
private struct HomeTabBar: ViewModifier {
    let tab: HomeNavTab
    @EnvironmentObject private var router: Router
    @State private var adding = false

    func body(content: Content) -> some View {
        content
            .safeAreaInset(edge: .bottom) { Color.clear.frame(height: router.regular ? 0 : HomeNavBar.inset) }
            .overlay(alignment: .bottom) {
                if !router.regular {
                    HomeNavBar(
                        selected: tab,
                        onVault: { router.popToRoot() },
                        onSearch: { router.searchHome() },
                        onAdd: { adding = true }
                    )
                }
            }
            .sheet(isPresented: $adding) {
                HomeAddItemSheet(first: nil) { kind in
                    adding = false
                    router.push(.new(kind))
                }
            }
    }
}

extension View {
    func homeTabBar(_ tab: HomeNavTab) -> some View {
        modifier(HomeTabBar(tab: tab))
    }
}

/// Focuses the search field, as tapping it does. `isPresented` instead shows it unfocused and on iOS 26
/// its close button then does nothing, so that path is for iOS 17 only. iOS 15/16 use the UIKit search bar.
private struct HomeSearchFocus: ViewModifier {
    let request: Int
    @Binding var isPresented: Bool
    @FocusState private var focused: Bool

    func body(content: Content) -> some View {
        if #available(iOS 18.0, *) {
            content
                .searchFocused($focused)
                .onChangeCompat(of: request) { _, _ in focused = true }
        } else if #available(iOS 17.0, *) {
            content.onChangeCompat(of: request) { _, _ in isPresented = true }
        } else {
            content.background(SearchBarFocus(request: request))
        }
    }
}

/// Before iOS 17: focuses the window's search bar whenever `request` changes.
private struct SearchBarFocus: UIViewRepresentable {
    let request: Int

    final class Coordinator {
        var request: Int
        init(request: Int) { self.request = request }
    }

    func makeCoordinator() -> Coordinator { Coordinator(request: request) }

    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        view.isUserInteractionEnabled = false
        return view
    }

    func updateUIView(_ view: UIView, context: Context) {
        guard request != context.coordinator.request else { return }
        context.coordinator.request = request
        DispatchQueue.main.async {
            guard let window = view.window else { return }
            Self.searchBar(in: window)?.becomeFirstResponder()
        }
    }

    private static func searchBar(in view: UIView) -> UISearchBar? {
        if let bar = view as? UISearchBar, !bar.isHidden { return bar }
        for subview in view.subviews {
            if let bar = searchBar(in: subview) { return bar }
        }
        return nil
    }
}

/// Before iOS 17 (no `searchable(isPresented:)`): mirrors the field's presence and closes it when set false.
private struct SearchPresence: View {
    @Binding var isPresented: Bool
    @Environment(\.isSearching) private var isSearching
    @Environment(\.dismissSearch) private var dismissSearch

    var body: some View {
        Color.clear
            .onChangeCompat(of: isSearching) { _, now in isPresented = now }
            .onChangeCompat(of: isPresented) { _, now in if !now && isSearching { dismissSearch() } }
    }
}

extension View {
    func homeSearchFocus(request: Int, isPresented: Binding<Bool>) -> some View {
        modifier(HomeSearchFocus(request: request, isPresented: isPresented))
    }

    /// `searchable(text:isPresented:)` on iOS 17; tracked by hand before.
    @ViewBuilder
    func homeSearchable(text: Binding<String>, isPresented: Binding<Bool>, placement: SearchFieldPlacement, prompt: String) -> some View {
        if #available(iOS 17.0, *) {
            searchable(text: text, isPresented: isPresented, placement: placement, prompt: prompt)
        } else {
            background(SearchPresence(isPresented: isPresented))
                .searchable(text: text, placement: placement, prompt: prompt)
        }
    }
}

private struct HomeUndoBar: ViewModifier {
    @Binding var item: Item?
    @Environment(\.look) private var look

    func body(content: Content) -> some View {
        content
            .overlay(alignment: .bottom) {
                if let trashed = item {
                    HStack(spacing: 12) {
                        Text(L("home_moved_to_trash")).font(.kcCallout).foregroundStyle(Palette.text)
                        Spacer(minLength: 8)
                        Button(L("home_undo")) {
                            HomeActions.restore(id: trashed.id)
                            item = nil
                        }
                        .font(.kcButton)
                        .foregroundStyle(look.accentText)
                    }
                    .padding(.horizontal, 16).padding(.vertical, 12)
                    .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(Palette.raised))
                    .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).stroke(Palette.line, lineWidth: 1))
                    .padding(.horizontal, 16)
                    .padding(.bottom, HomeNavBar.inset)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                    .task(id: trashed.id) {
                        try? await Task.sleep(nanoseconds: 4_000_000_000)
                        if !Task.isCancelled { item = nil }
                    }
                }
            }
            .animation(.easeOut(duration: 0.2), value: item)
    }
}

extension View {
    func homeUndoBar(item: Binding<Item?>) -> some View {
        modifier(HomeUndoBar(item: item))
    }
}

struct HomeAutofillBanner: View {
    let onOpen: () -> Void
    let onDismiss: () -> Void
    @Environment(\.look) private var look

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: cardRadius, style: .continuous)
        HStack(spacing: 8) {
            Button(action: onOpen) {
                HStack(spacing: 12) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(L("ios_banner_autofill_title")).font(.geist(15, .medium)).foregroundStyle(Palette.text)
                        Text(L("ios_banner_autofill_text")).font(.kcCaption).foregroundStyle(Palette.text.opacity(0.8))
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    Image(systemName: "chevron.right").foregroundStyle(look.accentText)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            Button(action: onDismiss) {
                Image(systemName: "xmark").font(.system(size: 12, weight: .semibold)).foregroundStyle(Palette.dim)
                    .frame(width: 28, height: 28)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(L("ios_dismiss"))
        }
        .padding(16)
        .glass(shape, tint: look.accent)
        .overlay(shape.strokeBorder(look.accent.opacity(0.4), lineWidth: 1))
        .padding(.horizontal, 4)
        .padding(.bottom, 6)
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets(top: 4, leading: 8, bottom: 0, trailing: 8))
    }
}

// MARK: Logins by site

/// An item, or a site's logins (`groupBySite`); the group sits at its first login.
enum HomeSiteEntry: Identifiable {
    case one(Item)
    /// Site, name (shared title or domain) and logins in their saved order.
    case site(String, String, [Item])

    var id: String {
        switch self {
        case .one(let item): return item.id
        case .site(let site, _, _): return "site:" + site
        }
    }

    static func group(_ items: [Item], bySite: Bool = true) -> [HomeSiteEntry] {
        guard bySite else { return items.map { HomeSiteEntry.one($0) } }
        return KeycoveCore.groupBySite(items: items, keepSingle: false).compactMap { group -> HomeSiteEntry? in
            if let site = group.site, group.items.count > 1 { return .site(site, group.name, group.items) }
            return group.items.first.map { HomeSiteEntry.one($0) }
        }
    }

    static func of(site: String, logins: [Item]) -> (name: String, logins: [Item]) {
        let group = KeycoveCore.groupBySite(items: logins, keepSingle: true).first { $0.site == site }
        return (group?.name ?? site, group?.items ?? logins)
    }
}

/// Open site groups per list, in memory only. Closed by default, open in search results.
@MainActor
final class HomeSiteFolds: ObservableObject {
    static let shared = HomeSiteFolds()

    @Published private var turned: [String: Set<String>] = [:]

    func isOpen(_ site: String, in list: String, startsOpen: Bool) -> Bool {
        (turned[list]?.contains(site) ?? false) != startsOpen
    }

    func toggle(_ site: String, in list: String) {
        var sites = turned[list] ?? []
        if sites.contains(site) { sites.remove(site) } else { sites.insert(site) }
        turned[list] = sites
    }
}

/// One list row each, so `onMove` indexes are the rows'.
private enum HomeSiteLine: Identifiable {
    case one(Item)
    case site(String, String, [Item])
    case login(Item, site: String)

    var id: String {
        switch self {
        case .one(let item), .login(let item, _): return item.id
        case .site(let site, _, _): return "site:" + site
        }
    }

    var ids: [String] {
        switch self {
        case .one(let item), .login(let item, _): return [item.id]
        case .site(_, _, let logins): return logins.map(\.id)
        }
    }
}

/// Rows with each multi-login site under one expandable row; `openAll` (search) starts all open.
/// `onReorder` (Favorites or a tag, no search) gets the ids in screen order, the moving ids and the gap
/// index counted before removal (core `moveInOrder`). A site row moves all its logins as one block.
struct HomeSiteRows: View {
    let entries: [HomeSiteEntry]
    var list = ""
    var openAll = false
    var codes = false
    var onReorder: ((_ visible: [String], _ moving: [String], _ toIndex: Int) -> Void)?
    let onTrash: (Item) -> Void
    @ObservedObject private var folds = HomeSiteFolds.shared
    @Environment(\.inSidebar) private var inSidebar
    @Environment(\.homeChoice) private var choice

    var body: some View {
        let lines = self.lines
        ForEach(lines) { line in
            switch line {
            case .one(let item):
                HomeListRow(item: item, codes: codes, onTrash: onTrash)
            case .site(let site, let name, let logins):
                // While choosing, a site row chooses all its logins; the chevron still opens it.
                HomeSiteRow(
                    site: site, name: name, logins: logins, open: folds.isOpen(site, in: list, startsOpen: openAll), choice: choice,
                    onTap: { [choice] in
                        if let choice, choice.active {
                            choice.toggle(logins.map(\.id))
                        } else {
                            fold(site)
                        }
                    },
                    onFold: { fold(site) },
                    onOpenSite: { [inSidebar] in
                        if inSidebar {
                            Router.shared?.open(.site(site))
                        } else {
                            Router.shared?.push(.site(site))
                        }
                    }
                )
            case .login(let item, let site):
                HomeListRow(item: item, codes: codes, subtitle: Self.line(item, site: site), nested: true, onTrash: onTrash)
            }
        }
        .onMove(perform: onReorder == nil ? nil : { source, destination in
            move(lines, from: source, to: destination)
        })
    }

    @MainActor private var lines: [HomeSiteLine] {
        var lines: [HomeSiteLine] = []
        lines.reserveCapacity(entries.count)
        for entry in entries {
            switch entry {
            case .one(let item):
                lines.append(.one(item))
            case .site(let site, let name, let logins):
                lines.append(.site(site, name, logins))
                if folds.isOpen(site, in: list, startsOpen: openAll) {
                    lines.append(contentsOf: logins.map { HomeSiteLine.login($0, site: site) })
                }
            }
        }
        return lines
    }

    /// Maps `onMove` rows (counted before removal) to ids for `onReorder`.
    @MainActor
    private func move(_ lines: [HomeSiteLine], from source: IndexSet, to destination: Int) {
        guard let onReorder else { return }
        // Ids in screen order: a site's logins at its row, open or not (open rows add none).
        var visible: [String] = []
        for line in lines {
            if case .login = line { continue }
            visible.append(contentsOf: line.ids)
        }
        var position: [String: Int] = [:]
        for (index, id) in visible.enumerated() where position[id] == nil { position[id] = index }
        var moving = source.filter { lines.indices.contains($0) }.flatMap { lines[$0].ids }
        guard !moving.isEmpty else { return }
        // A chosen row carries every chosen item.
        if let choice, choice.active, moving.allSatisfy(choice.ids.contains) {
            moving = visible.filter(choice.ids.contains)
        }
        // The gap before a row is where its first id is.
        let toIndex = destination < lines.count ? (lines[destination].ids.first.flatMap { position[$0] } ?? visible.count) : visible.count
        onReorder(visible, moving, toIndex)
    }

    private func fold(_ site: String) {
        withAnimation(.easeOut(duration: 0.2)) { folds.toggle(site, in: list) }
    }

    static func line(_ item: Item, site: String) -> String? {
        let host = KeycoveCore.hostOf(url: item.urls.first ?? "")
        let other = !host.isEmpty && host != site ? host : nil
        let parts = [item.subtitle.isEmpty ? nil : item.subtitle, other].compactMap { $0 }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }
}

private struct HomeSiteRow: View {
    let site: String
    let name: String
    let logins: [Item]
    let open: Bool
    let choice: HomeChoice?
    let onTap: () -> Void
    let onFold: () -> Void
    let onOpenSite: () -> Void
    @Environment(\.homeArrange) private var arrange
    @Environment(\.homeSelected) private var selection
    @Environment(\.look) private var look

    private var selected: Bool { selection == .site(site) }

    var body: some View {
        let count = Lp("site_group_accounts", logins.count)
        HStack(spacing: 0) {
            Button(action: onTap) {
                HStack(spacing: 14) {
                    HomeItemBadge(item: logins[0], size: 40).frame(width: 40)
                    VStack(alignment: .leading, spacing: 2) {
                        HStack(spacing: 6) {
                            Text(name).font(.geist(16, .semibold)).foregroundStyle(Palette.text).lineLimit(1)
                            if logins.contains(where: \.favorite) {
                                Image(systemName: "star.fill").font(.system(size: 12)).foregroundStyle(homeFavoriteColor)
                            }
                        }
                        Text(name == site ? count : "\(site) · \(count)")
                            .font(.kcCallout).foregroundStyle(Palette.dim).lineLimit(1)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    if let choice { HomeChoiceCheck(choice: choice, ids: logins.map(\.id)) }
                }
                .padding(.leading, 10)
                .padding(.vertical, 9)
                .contentShape(Rectangle())
            }
            .buttonStyle(HomeRowButtonStyle())
            .accessibilityHint(L("home_site_expand"))
            Button(action: onFold) {
                Image(systemName: "chevron.right")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(Palette.dim)
                    .rotationEffect(.degrees(open ? 90 : 0))
                    .frame(width: 40, height: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.borderless)
            .accessibilityLabel(L("home_site_expand"))
            .accessibilityAddTraits(open ? .isSelected : [])
        }
        .homeRowCard(tint: selected ? look.accent : nil)
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .homeRowInsets()
        .homeRowPreviewShape()
        .contextMenu {
            Button(action: onOpenSite) {
                Label(L("open"), systemImage: "rectangle.grid.1x2")
            }
            if let choice {
                Button {
                    choice.start(with: logins.map(\.id))
                } label: {
                    Label(L("select"), systemImage: "checkmark.circle")
                }
            }
            if let arrange {
                Button(action: arrange) {
                    Label(L("home_arrange"), systemImage: "arrow.up.arrow.down")
                }
            }
        }
    }
}

// MARK: - Authenticator cards

/// One list row per line of cards so only visible lines draw (one grid row would draw every card).
struct HomeCodeGrid: View {
    let items: [Item]
    var columns = 2
    let onTrash: (Item) -> Void

    static let cardWidth: CGFloat = 158
    static let spacing: CGFloat = 12

    static func columns(width: CGFloat) -> Int {
        max(1, Int((width - 2 * spacing + spacing) / (cardWidth + spacing)))
    }

    var body: some View {
        let columns = max(self.columns, 1)
        let lines = stride(from: 0, to: items.count, by: columns).map { Array(items[$0..<min($0 + columns, items.count)]) }
        ForEach(lines, id: \.first?.id) { line in
            HStack(alignment: .top, spacing: Self.spacing) {
                ForEach(line, id: \.id) { item in
                    HomeCodeCard(item: item, onTrash: onTrash)
                }
                ForEach(0..<(columns - line.count), id: \.self) { _ in
                    Color.clear.frame(maxWidth: .infinity, maxHeight: 1)
                }
            }
            .listRowBackground(Color.clear)
            .listRowSeparator(.hidden)
            .listRowInsets(EdgeInsets(top: Self.spacing / 2, leading: Self.spacing, bottom: Self.spacing / 2, trailing: Self.spacing))
        }
    }
}

/// Tap copies; holding it (or the chevron) opens the item. Fixed part heights keep a row's cards aligned.
private struct HomeCodeCard: View {
    let item: Item
    let onTrash: (Item) -> Void
    @State private var copied = false
    @Environment(\.homeSelected) private var selection
    @Environment(\.inSidebar) private var inSidebar
    @Environment(\.homeChoice) private var choice
    @Environment(\.look) private var look

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 8) {
                HomeItemBadge(item: item, size: 28).frame(width: 28)
                Text(item.title.isEmpty ? L("untitled") : item.title)
                    .font(.geist(14, .semibold)).foregroundStyle(Palette.text).lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Button { HomeActions.toggleFavorite(item) } label: {
                    Image(systemName: item.favorite ? "star.fill" : "star")
                        .font(.system(size: 14))
                        .foregroundStyle(item.favorite ? homeFavoriteColor : Palette.dim)
                        .frame(width: 28, height: 28)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.borderless)
                .accessibilityLabel(L(item.favorite ? "home_unfavorite" : "home_add_favorite"))
            }
            .frame(height: 30)
            HStack(spacing: 4) {
                Text(item.subtitle.isEmpty ? " " : item.subtitle)
                    .font(.kcCaption).foregroundStyle(Palette.dim).lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if let choice { HomeChoiceCheck(choice: choice, ids: [item.id], size: 18).frame(height: 24) }
                Button(action: open) {
                    Image(systemName: "chevron.right")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Palette.dim)
                        .frame(width: 28, height: 24)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.borderless)
                .accessibilityLabel(L("codes_open_details"))
            }
            .frame(height: 24)
            Spacer(minLength: 12)
            HomeCodeLine(id: item.id, copied: copied).frame(height: 32)
        }
        .padding(12)
        .frame(maxWidth: .infinity, minHeight: 124, alignment: .topLeading)
        .glass(shape)
        .overlay(shape.stroke(selected ? look.accent.opacity(0.7) : Color.clear, lineWidth: 1))
        .contentShape(shape)
        .contentShape(.contextMenuPreview, shape)
        .onTapGesture(perform: tap)
        .contextMenu {
            Button(action: open) { Label(L("codes_open_details"), systemImage: "info.circle") }
            Button(action: copy) { Label(L("home_copy_code"), systemImage: "doc.on.doc") }
            Button {
                HomeActions.toggleFavorite(item)
            } label: {
                Label(L(item.favorite ? "home_unfavorite" : "home_add_favorite"), systemImage: item.favorite ? "star.slash" : "star")
            }
            Button {
                HomeActions.setArchived(item, true)
            } label: {
                Label(L("archive_action"), systemImage: "archivebox")
            }
            if let choice {
                Button { choice.start(with: [item.id]) } label: { Label(L("select"), systemImage: "checkmark.circle") }
            }
            Button(role: .destructive) { onTrash(item) } label: { Label(L("move_to_trash"), systemImage: "trash") }
        }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isButton)
        .accessibilityHint(L("codes_tap_to_copy"))
    }

    private var selected: Bool { selection == .detail(item.id) }

    private func open() {
        Router.shared?.openItem(item, inSidebar: inSidebar)
    }

    private func tap() {
        if let choice, choice.active {
            choice.toggle([item.id])
        } else {
            copy()
        }
    }

    private func copy() {
        guard let value = TotpCache.code(item.id)?.code, !value.isEmpty else { return }
        Clipboard.copy(value, secret: true, toast: false)
        Session.shared.recordUse(item.id)
        copied = true
        Task {
            try? await Task.sleep(nanoseconds: 1_200_000_000)
            copied = false
        }
    }
}

/// The only part of the card that redraws each second.
private struct HomeCodeLine: View {
    let id: String
    let copied: Bool

    var body: some View {
        TotpTicker(id: id) { code in
            line(code)
        }
    }

    private func line(_ code: TotpCode?) -> some View {
        let low = (code?.remaining ?? 99) <= 5
        return HStack(spacing: 8) {
            ZStack(alignment: .leading) {
                Text("000 000").font(.geistMono(24)).hidden()
                if copied {
                    Label(L("copied"), systemImage: "checkmark")
                        .font(.geist(15, .semibold)).foregroundStyle(Palette.success).lineLimit(1)
                        .transition(.opacity)
                } else if let code {
                    Text(KeycoveCore.groupCode(code: code.code))
                        .font(.geistMono(24))
                        .foregroundStyle(low ? Palette.danger : Palette.text)
                        .lineLimit(1).minimumScaleFactor(0.6)
                        .numericTextTransition()
                        .transition(.opacity)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if let code {
                CountdownRing(period: code.period, low: low, size: 24)
            }
        }
        .animation(.easeOut(duration: 0.18), value: copied)
        .animation(.easeOut(duration: 0.25), value: code?.code)
    }
}
