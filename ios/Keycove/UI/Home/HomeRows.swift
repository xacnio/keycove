import SwiftUI
import UIKit
import KeycoveCore

// The rows of the lists and what lies over them. (Android's `home/HomeRow.kt`, `home/Tiles.kt`, the list parts of `VaultHome.kt`.)

/// The pressed state of a list row, cut to the row's card.
struct HomeRowButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .background(
                RoundedRectangle(cornerRadius: homeRowRadius, style: .continuous)
                    .fill(Color.white.opacity(configuration.isPressed ? 0.08 : 0))
            )
    }
}

private struct HomeSelectedKey: EnvironmentKey {
    static let defaultValue: Route? = nil
}

extension EnvironmentValues {
    /// The screen open in an iPad's detail column, for the rows to mark; nil on a phone. A value rather than the router
    /// itself, so the rows aren't drawn again whenever a screen is pushed.
    var homeSelected: Route? {
        get { self[HomeSelectedKey.self] }
        set { self[HomeSelectedKey.self] = newValue }
    }
}

private struct HomeSelection: ViewModifier {
    @EnvironmentObject private var router: Router

    func body(content: Content) -> some View {
        content.environment(\.homeSelected, router.regular ? router.current : nil)
    }
}

extension View {
    /// Tells the rows inside which screen an iPad's detail column shows (`homeSelected`).
    func homeSelection() -> some View {
        modifier(HomeSelection())
    }
}

extension Router {
    /// Opens an item: a login lands inside its site's grid, so Back shows the site's other accounts (as the desktop
    /// does) instead of jumping out to the list it came from; anything else opens on its own.
    func openItem(_ item: Item, inSidebar: Bool) {
        let site = (item.kind == "login" ? item.site : nil).flatMap { $0.isEmpty ? nil : $0 }
        if inSidebar {
            if let site { open(.site(site)); push(.detail(item.id)) } else { open(.detail(item.id)) }
        } else {
            if let site, current != .site(site) { push(.site(site)) }
            push(.detail(item.id))
        }
    }
}

/// The corner of a row's card of glass; rows stand apart by `homeRowGap`.
let homeRowRadius: CGFloat = 14
let homeRowGap: CGFloat = 6

extension View {
    /// A list row's card: its own rounded pane of glass, the accent's tint when it is the open one on an iPad. (Not
    /// clipped: a clip is a mask Core Animation draws apart for every row; the pressed state is cut to the card instead.)
    func homeRowCard(tint: Color? = nil) -> some View {
        glass(RoundedRectangle(cornerRadius: homeRowRadius, style: .continuous), tint: tint)
    }

    /// The list row around a card, half the gap above and below so cards stand `homeRowGap` apart.
    func homeRowInsets(leading: CGFloat = 8) -> some View {
        listRowInsets(EdgeInsets(top: homeRowGap / 2, leading: leading, bottom: homeRowGap / 2, trailing: 8))
    }
}

/// One item in a list: its picture, title and subtitle, and what it has (a star, a one-time code, a card's bank, an expiry).
/// Tapping the row calls `onOpen`; `trailing` sits at its end and takes its own taps.
struct HomeItemRow<Trailing: View>: View {
    let item: Item
    var subtitle: String?
    let onOpen: () -> Void
    private let trailing: Trailing
    @Environment(\.homeSelected) private var selection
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
                    // Cards are wider than the square tiles; every row keeps the same slot so titles line up.
                    HomeItemBadge(item: item, size: 40)
                        .frame(width: item.kind == "card" && item.card != nil ? 40 * 1.55 : 40)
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
        // On an iPad the open item stays marked in the sidebar.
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
            HomeExpiryTag(expiry: item.expiry)
            Spacer(minLength: 0)
        }
    }

    @ViewBuilder private var secondLine: some View {
        let second = subtitle ?? (item.subtitle.isEmpty ? item.homeHost : item.subtitle)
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

/// A row in a list on home: tap opens, swipe right stars, swipe left moves it to the trash, a long press offers copying and the
/// same actions. `codes` shows the live one-time code at the end, as the desktop's Authenticator page does.
struct HomeListRow: View {
    let item: Item
    var codes = false
    /// Shown under the title instead of the item's own second line.
    var subtitle: String?
    /// One of a site's logins, under its site's row: drawn a step in.
    var nested = false
    let onTrash: (Item) -> Void
    @Environment(\.inSidebar) private var inSidebar

    var body: some View {
        // From the iPad's sidebar an item opens in the detail column; from a list inside it, on top of that list.
        HomeItemRow(item: item, subtitle: subtitle, onOpen: { [inSidebar] in
            Router.shared?.openItem(item, inSidebar: inSidebar)
        }) {
            if codes && item.hasTotp { HomeLiveCode(id: item.id) }
        }
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .homeRowInsets(leading: nested ? 30 : 8)
        // No swipe actions: scrolling a long list set them off by mistake; the menu has them.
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
            Button(role: .destructive) {
                onTrash(item)
            } label: {
                Label(L("move_to_trash"), systemImage: "trash")
            }
        }
    }
}

/// The current one-time code with its countdown; tap to copy. It follows the shared clock (`TotpTicker`).
struct HomeLiveCode: View {
    let id: String

    var body: some View {
        TotpTicker(id: id) { code in
            if let code { content(code) } else { Color.clear.frame(width: 1, height: 1) }
        }
    }

    private func content(_ current: TotpCode) -> some View {
        let low = current.remaining <= 5
        let digits = Array(current.code)
        let size = digits.count == 8 ? 4 : 3
        let spaced = stride(from: 0, to: digits.count, by: size)
            .map { String(digits[$0..<min($0 + size, digits.count)]) }
            .joined(separator: " ")
        return Button {
            Clipboard.copy(current.code, secret: true)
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

/// A card's bank and network as a small coloured chip under its title.
struct HomeCardChip: View {
    let card: CardSummary

    var body: some View {
        let network = card.network.map { String($0.prefix(1)).uppercased() + String($0.dropFirst()) }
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

/// The picture before an item's title, as the desktop draws it: a small card for cards, the site's icon when there is one,
/// the kind's glyph for technical kinds, a letter for the rest. A site icon not decoded yet is decoded off the main thread
/// (the kind's tile shows meanwhile); `Session.reload` decodes them all ahead.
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
            // Its corners were cut when it was decoded: no mask to draw for each row.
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

enum HomeSiteIconLook { case inset, light, full }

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

/// Decoded site icons, kept by item and change. Decoding (base64, the PNG itself, a look at its pixels) runs off the main
/// thread; the picture comes out decoded, so drawing it later costs nothing.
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
    /// About the largest an icon is drawn (52 points at 3×).
    private static let maxPixels = 160

    /// The item's icon's key, or nil when it has none: its id and when it last changed (and the icon's length, in case it
    /// came without a change).
    static func key(_ item: Item) -> String? {
        guard let icon = item.icon, !icon.isEmpty else { return nil }
        return "\(item.id)|\(item.updatedAt)|\(icon.utf8.count)"
    }

    static func cached(_ key: String) -> HomeSiteIcon? {
        cache.object(forKey: key as NSString)
    }

    /// The icon, decoded off the main thread; nil when it can't be read.
    static func load(_ item: Item) async -> HomeSiteIcon? {
        guard let key = key(item), let encoded = item.icon else { return nil }
        if let found = cached(key) { return found }
        return await withCheckedContinuation { continuation in
            queue.async { continuation.resume(returning: decode(key: key, base64: encoded)) }
        }
    }

    /// Decodes every item's icon ahead, in the background, so the lists find them ready.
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
        let look = look(of: image)
        let icon = HomeSiteIcon(key: key, image: look == .full ? rounded(image) : UIImage(cgImage: image), look: look)
        cache.setObject(icon, forKey: key as NSString)
        return icon
    }

    /// The picture decoded now (not when first drawn, on the main thread), no larger than it is ever drawn.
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

    /// A square icon with the tile's corners cut (a quarter of its side), drawn once here instead of clipped on screen.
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

    /// As the desktop decides: opaque squares fill the tile, dark see-through logos get a light one.
    private static func look(of cg: CGImage) -> HomeSiteIconLook {
        let side = 48
        var pixels = [UInt8](repeating: 0, count: side * side * 4)
        let drawn = pixels.withUnsafeMutableBytes { buffer -> Bool in
            guard let context = CGContext(
                data: buffer.baseAddress, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side * 4,
                space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            ) else { return false }
            context.draw(cg, in: CGRect(x: 0, y: 0, width: side, height: side))
            return true
        }
        guard drawn else { return .inset }
        var weight = 0.0, luminance = 0.0
        var clear = 0
        for index in 0..<(side * side) {
            let r = Double(pixels[index * 4]) / 255
            let g = Double(pixels[index * 4 + 1]) / 255
            let b = Double(pixels[index * 4 + 2]) / 255
            let a = Double(pixels[index * 4 + 3]) / 255
            if a < 0.5 { clear += 1 }
            // Premultiplied already: the colour is alpha × colour.
            luminance += 0.2126 * r + 0.7152 * g + 0.0722 * b
            weight += a
        }
        func solid(_ x: Int, _ y: Int) -> Bool { pixels[(y * side + x) * 4 + 3] >= 0xF0 }
        let count = side * side
        if cg.width == cg.height, clear * 50 < count, solid(0, 0), solid(side - 1, 0), solid(0, side - 1), solid(side - 1, side - 1) {
            return .full
        }
        let seeThrough = clear * 10 > count
        return (seeThrough && weight > 0 && luminance / weight < 0.32) ? .light : .inset
    }
}

// MARK: - List pieces

/// What the list shows and how many, and how it is sorted.
struct HomeListHeader: View {
    let label: String
    let count: Int
    @Binding var sort: String

    var body: some View {
        HStack(spacing: 8) {
            Text(label).font(.geist(16, .semibold)).foregroundStyle(Palette.text).lineLimit(1).onBackdrop()
            Text("\(count)").font(.geistMono(13)).foregroundStyle(Palette.onBackdropText).onBackdrop()
            Spacer()
            Menu {
                ForEach([HomeCategory.sortUsed, HomeCategory.sortChanged, HomeCategory.sortName], id: \.self) { option in
                    Button {
                        sort = option
                        HomeCategory.sort = option
                    } label: {
                        if option == sort {
                            Label(homeSortLabel(option), systemImage: "checkmark")
                        } else {
                            Text(homeSortLabel(option))
                        }
                    }
                }
            } label: {
                // On a small chip of glass, as it sits right on the backdrop.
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

/// A small heading inside the list: a bank's name over its cards.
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

/// "N technical items in the protected section · Unlock", under All while the section is locked.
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

/// What a list shows when there is nothing to show.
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
        // A pane of glass, so the words read on any backdrop.
        .glass(RoundedRectangle(cornerRadius: cardRadius, style: .continuous))
        .padding(.horizontal, 4)
        .padding(.top, vaultEmpty && !searching ? 24 : 48)
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
    }
}

// MARK: - Overlays

/// The "New item" button, over the bottom of a list: an iPad's, where the floating bar (`HomeNavBar`) is not shown.
struct HomeAddButton: View {
    /// ⌘N, for the one button that is the home screen's.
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

/// The tabs of the floating bar at the bottom of home and the category lists.
enum HomeNavTab: Hashable {
    case vault, search, generator, settings
}

/// The floating bar over the bottom of home and the category lists: the vault, search, a new item in the middle, the
/// password generator and the settings. A capsule of glass centered above the home indicator (Liquid Glass on iOS 26,
/// the blurred material before it); it steps aside while the keyboard is up. Phones only: an iPad has the sidebar.
struct HomeNavBar: View {
    /// The tab that is lit.
    let selected: HomeNavTab
    /// ⌘N and ⌘, on the home screen's own bar.
    var shortcuts = false
    let onVault: () -> Void
    let onSearch: () -> Void
    let onAdd: () -> Void
    @EnvironmentObject private var router: Router
    @Environment(\.look) private var look
    @State private var keyboard = false
    @State private var taps = 0

    /// Room a list leaves at its bottom so its last rows can scroll out from under the bar.
    static let inset: CGFloat = 96

    var body: some View {
        bar
            .padding(.bottom, 12)
            .opacity(keyboard ? 0 : 1)
            .offset(y: keyboard ? 40 : 0)
            .allowsHitTesting(!keyboard)
            .accessibilityHidden(keyboard)
            .animation(.easeOut(duration: 0.2), value: keyboard)
            // The bar stays where it is while the keyboard comes up (and hides), instead of riding on top of it.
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

/// The floating bar on a screen that is one of its tabs (the generator, the settings), so it stays put while moving
/// between them. Phones only, like the bar.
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
    /// The floating bar under a screen that is one of its tabs.
    func homeTabBar(_ tab: HomeNavTab) -> some View {
        modifier(HomeTabBar(tab: tab))
    }
}

/// The floating bar's Search: puts the cursor in the screen's search field, which brings the search up as a tap on the
/// field does. Setting `isPresented` instead shows the search unfocused, and on iOS 26 its close button then does
/// nothing; that stays only for iOS 17, which has no way to focus the field. iOS 15 and 16 have neither: the field's
/// UIKit search bar is asked for the cursor.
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

/// Before iOS 17: gives the cursor to the search bar in this screen's window each time `request` changes.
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

/// Before iOS 17 (no `searchable(isPresented:)`): keeps `isPresented` in step with the search field, which the views inside
/// a `searchable` can see, and closes the field when `isPresented` is set to false.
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
    /// Focuses the search field of the `searchable` above whenever `request` changes.
    func homeSearchFocus(request: Int, isPresented: Binding<Bool>) -> some View {
        modifier(HomeSearchFocus(request: request, isPresented: isPresented))
    }

    /// A search field whose presence is `isPresented` (`searchable(text:isPresented:)`, iOS 17; followed by hand before).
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

/// "Moved to Trash · Undo", at the bottom of a list for a few seconds after an item was trashed.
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
    /// The Undo bar for a list: set `item` when something was moved to the trash.
    func homeUndoBar(item: Binding<Item?>) -> some View {
        modifier(HomeUndoBar(item: item))
    }
}

/// The AutoFill hint on home while Keycove isn't an AutoFill provider yet.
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

/// A list row once a site's logins are put together (`group_by_site` in keycove-core): an item on its own, or the
/// logins of one site. A site's group sits where its first login was; even a site with one login opens its own screen.
enum HomeSiteEntry: Identifiable {
    case one(Item)
    case site(String, [Item])

    var id: String {
        switch self {
        case .one(let item): return item.id
        case .site(let site, _): return "site:" + site
        }
    }

    /// The logins' title when they all share it ("Kick"), the site's domain otherwise.
    static func name(of site: String, logins: [Item]) -> String {
        let titles = Set(logins.map { $0.title.trimmingCharacters(in: .whitespaces).lowercased() })
        if titles.count == 1, let first = logins.first?.title.trimmingCharacters(in: .whitespaces), !first.isEmpty { return first }
        return site
    }

    /// A site's logins in the order put in (here or on the desktop); unranked ones after, as they came.
    static func ranked(_ logins: [Item]) -> [Item] {
        logins.enumerated()
            .sorted { ($0.element.siteRank ?? .max, $0.offset) < ($1.element.siteRank ?? .max, $1.offset) }
            .map(\.element)
    }

    static func group(_ items: [Item]) -> [HomeSiteEntry] {
        var entries: [HomeSiteEntry] = []
        var members: [String: [Item]] = [:]
        for item in items {
            guard let site = item.site else {
                entries.append(.one(item))
                continue
            }
            if members[site] == nil { entries.append(.site(site, [])) }
            members[site, default: []].append(item)
        }
        return entries.map { entry in
            guard case .site(let site, _) = entry, let found = members[site] else { return entry }
            // A single login still becomes a site, so it opens the same grid (with "Add account") as one with many.
            return .site(site, ranked(found))
        }
    }
}

/// The rows of a list with each site's logins under one row, which opens the site's own screen: its logins as cards, to
/// copy from, star and put in order (as on the desktop). `openAll` lists every login under its site instead, as a search
/// does, so what was found is in sight.
struct HomeSiteRows: View {
    /// The rows, put together by site (`HomeSiteEntry.group`): worked out once by the screen, not on every redraw.
    let entries: [HomeSiteEntry]
    var openAll = false
    var codes = false
    let onTrash: (Item) -> Void
    @Environment(\.inSidebar) private var inSidebar

    var body: some View {
        ForEach(entries) { entry in
            switch entry {
            case .one(let item):
                HomeListRow(item: item, codes: codes, onTrash: onTrash)
            case .site(let site, let logins):
                HomeSiteRow(site: site, logins: logins, open: openAll) { [inSidebar] in
                    if inSidebar { Router.shared?.open(.site(site)) } else { Router.shared?.push(.site(site)) }
                }
                .disabled(openAll)
                if openAll {
                    ForEach(logins, id: \.id) { item in
                        HomeListRow(item: item, codes: codes, subtitle: Self.line(item, site: site), nested: true, onTrash: onTrash)
                    }
                }
            }
        }
    }

    /// A login's second line under its site: who it is for, and its own host when that is not the site itself.
    static func line(_ item: Item, site: String) -> String? {
        let host = item.homeHost.lowercased()
        let other = !host.isEmpty && host != site ? host : nil
        let parts = [item.subtitle.isEmpty ? nil : item.subtitle, other].compactMap { $0 }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }
}

/// The row of a site with more than one login: its picture, its name, how many logins, and a chevron to its screen.
private struct HomeSiteRow: View {
    let site: String
    let logins: [Item]
    let open: Bool
    let onToggle: () -> Void
    @Environment(\.homeSelected) private var selection
    @Environment(\.look) private var look

    private var name: String { HomeSiteEntry.name(of: site, logins: logins) }
    private var selected: Bool { selection == .site(site) }

    var body: some View {
        Button(action: onToggle) {
            HStack(spacing: 14) {
                HomeItemBadge(item: logins[0], size: 40).frame(width: 40)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(name).font(.geist(16, .semibold)).foregroundStyle(Palette.text).lineLimit(1)
                        if logins.contains(where: \.favorite) {
                            Image(systemName: "star.fill").font(.system(size: 12)).foregroundStyle(homeFavoriteColor)
                        }
                    }
                    Text(name == site ? Lp("home_site_accounts", logins.count) : "\(site) · \(Lp("home_site_accounts", logins.count))")
                        .font(.kcCallout).foregroundStyle(Palette.dim).lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Image(systemName: "chevron.right")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(Palette.dim)
                    .rotationEffect(.degrees(open ? 90 : 0))
                    .padding(.trailing, 6)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 9)
            .contentShape(Rectangle())
        }
        .buttonStyle(HomeRowButtonStyle())
        .homeRowCard(tint: selected ? look.accent : nil)
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .homeRowInsets()
        .accessibilityHint(L("home_site_expand"))
    }
}

// MARK: - Authenticator cards

/// The Authenticator category as a grid of code cards: two columns on a phone, more where there is room. Each line of cards
/// is a row of the list, so only the lines in sight are drawn (one grid in one row would draw every card at once).
struct HomeCodeGrid: View {
    let items: [Item]
    var columns = 2
    let onTrash: (Item) -> Void

    /// Room a card needs, and between cards: the list's width gives the columns.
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

/// One authenticator: who it is, a star, the live code big enough to read across the room and its countdown. A tap copies
/// the code; holding it (or the chevron) opens the item. Every part has a fixed height, so the cards of a row line up.
private struct HomeCodeCard: View {
    let item: Item
    let onTrash: (Item) -> Void
    @State private var copied = false
    @Environment(\.homeSelected) private var selection
    @Environment(\.inSidebar) private var inSidebar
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
        .onTapGesture(perform: copy)
        .contextMenu {
            Button(action: open) { Label(L("codes_open_details"), systemImage: "info.circle") }
            Button(action: copy) { Label(L("home_copy_code"), systemImage: "doc.on.doc") }
            Button {
                HomeActions.toggleFavorite(item)
            } label: {
                Label(L(item.favorite ? "home_unfavorite" : "home_add_favorite"), systemImage: item.favorite ? "star.slash" : "star")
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

    private func copy() {
        guard let value = TotpCache.code(item.id)?.code, !value.isEmpty else { return }
        Clipboard.copy(value, secret: true, toast: false)
        copied = true
        Task {
            try? await Task.sleep(nanoseconds: 1_200_000_000)
            copied = false
        }
    }

    /// "482913" → "482 913", "12345678" → "1234 5678".
    static func spaced(_ code: String) -> String {
        let digits = Array(code)
        let size = digits.count == 8 ? 4 : 3
        return stride(from: 0, to: digits.count, by: size)
            .map { String(digits[$0..<min($0 + size, digits.count)]) }
            .joined(separator: " ")
    }
}

/// A card's code and its ring, on the shared clock; a check for a moment after a copy. The only part of the card that
/// redraws as the seconds pass.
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
                // The line's width and height before the first code arrives.
                Text("000 000").font(.geistMono(24)).hidden()
                if copied {
                    Label(L("copied"), systemImage: "checkmark")
                        .font(.geist(15, .semibold)).foregroundStyle(Palette.success).lineLimit(1)
                        .transition(.opacity)
                } else if let code {
                    Text(HomeCodeCard.spaced(code.code))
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
