import SwiftUI
import UIKit
import KeycoveCore

// The rows of the lists and what lies over them. (Android's `home/HomeRow.kt`, `home/Tiles.kt`, the list parts of `VaultHome.kt`.)

/// The pressed state of a list row.
struct HomeRowButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .background(Color.white.opacity(configuration.isPressed ? 0.07 : 0))
    }
}

/// One item in a list: its picture, title and subtitle, and what it has (a star, a one-time code, a card's bank, an expiry).
/// Tapping the row calls `onOpen`; `trailing` sits at its end and takes its own taps.
struct HomeItemRow<Trailing: View>: View {
    let item: Item
    var subtitle: String?
    let onOpen: () -> Void
    private let trailing: Trailing
    @EnvironmentObject private var router: Router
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
        .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(selected ? look.accent.opacity(0.18) : Color.clear))
        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
    }

    private var selected: Bool { router.regular && router.current == .detail(item.id) }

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
                    Text(second).font(.kcCallout).foregroundStyle(Palette.mute).lineLimit(1)
                }
                HomeCardChip(card: card)
            }
            .padding(.top, 2)
        } else if !second.isEmpty {
            Text(second).font(.kcCallout).foregroundStyle(Palette.mute).lineLimit(1)
        } else if let kind = HomeKinds.of(item.kind) {
            Text(kind.name).font(.kcCallout).foregroundStyle(Palette.mute).lineLimit(1)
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
    let onTrash: (Item) -> Void
    @EnvironmentObject private var router: Router
    @Environment(\.inSidebar) private var inSidebar

    var body: some View {
        // From the iPad's sidebar an item opens in the detail column; from a list inside it, on top of that list.
        HomeItemRow(item: item, onOpen: { if inSidebar { router.open(.detail(item.id)) } else { router.push(.detail(item.id)) } }) {
            if codes && item.hasTotp { HomeLiveCode(id: item.id) }
        }
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets(top: 1, leading: 8, bottom: 1, trailing: 8))
        .swipeActions(edge: .leading, allowsFullSwipe: true) {
            Button {
                HomeActions.toggleFavorite(item)
            } label: {
                Label(L(item.favorite ? "home_unfavorite" : "home_add_favorite"), systemImage: item.favorite ? "star.slash" : "star.fill")
            }
            .tint(homeFavoriteColor)
        }
        .swipeActions(edge: .trailing, allowsFullSwipe: true) {
            Button(role: .destructive) {
                onTrash(item)
            } label: {
                Label(L("move_to_trash"), systemImage: "trash")
            }
        }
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

/// The current one-time code with its countdown; tap to copy.
struct HomeLiveCode: View {
    let id: String
    @State private var code: TotpCode?

    var body: some View {
        Group {
            if let code { content(code) }
        }
        .task(id: id) {
            while !Task.isCancelled {
                code = try? KeycoveCore.totpCode(id: id)
                let millis = Int(Date().timeIntervalSince1970 * 1000) % 1000
                try? await Task.sleep(nanoseconds: UInt64(1000 - millis) * 1_000_000)
            }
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
                CountdownRing(fraction: Double(current.remaining) / Double(max(current.period, 1)), low: low, size: 18)
                Image(systemName: "doc.on.doc").font(.system(size: 12)).foregroundStyle(Palette.mute)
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
/// the kind's glyph for technical kinds, a letter for the rest.
struct HomeItemBadge: View {
    let item: Item
    var size: CGFloat = 40

    var body: some View {
        if item.kind != "card", let encoded = item.icon, let icon = HomeSiteIcons.load(encoded) {
            siteTile(icon)
        } else {
            ItemBadge(item: item, size: size)
        }
    }

    @ViewBuilder
    private func siteTile(_ icon: HomeSiteIcon) -> some View {
        let shape = RoundedRectangle(cornerRadius: size * 0.25, style: .continuous)
        switch icon.look {
        case .full:
            Image(uiImage: icon.image).resizable().scaledToFill()
                .frame(width: size, height: size).clipShape(shape)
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
    let image: UIImage
    let look: HomeSiteIconLook

    init(image: UIImage, look: HomeSiteIconLook) {
        self.image = image
        self.look = look
    }
}

/// Decoded site icons, kept for the next row.
enum HomeSiteIcons {
    private static let cache = NSCache<NSString, HomeSiteIcon>()
    private static var failed = Set<String>()

    static func load(_ base64: String) -> HomeSiteIcon? {
        let key = base64 as NSString
        if let cached = cache.object(forKey: key) { return cached }
        if failed.contains(base64) { return nil }
        let trimmed = base64.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let data = Data(base64Encoded: trimmed, options: .ignoreUnknownCharacters), let image = UIImage(data: data) else {
            failed.insert(base64)
            return nil
        }
        let icon = HomeSiteIcon(image: image, look: look(of: image))
        cache.setObject(icon, forKey: key)
        return icon
    }

    /// As the desktop decides: opaque squares fill the tile, dark see-through logos get a light one.
    private static func look(of image: UIImage) -> HomeSiteIconLook {
        guard let cg = image.cgImage else { return .inset }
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
            Text(label).font(.geist(15, .medium)).foregroundStyle(Palette.text).lineLimit(1)
            Text("\(count)").font(.geistMono(12)).foregroundStyle(Palette.mute)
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
                HStack(spacing: 6) {
                    Image(systemName: "arrow.up.arrow.down").font(.system(size: 13)).foregroundStyle(Palette.mute)
                    Text(homeSortLabel(sort)).font(.kcLabel).foregroundStyle(Palette.dim)
                }
                .padding(.horizontal, 10).padding(.vertical, 8)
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
            Text(name).font(.kcLabel).foregroundStyle(Palette.mute)
            Text("\(count)").font(.geistMono(11)).foregroundStyle(Palette.mute.opacity(0.6))
        }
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
                Image(systemName: homeGlyph("Lock")).font(.system(size: 14)).foregroundStyle(Palette.mute)
                Text(Lp("home_locked_note", count)).font(.kcCallout).foregroundStyle(Palette.dim)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Text(L("home_unlock")).font(.kcButton).foregroundStyle(look.accentText)
            }
            .padding(.horizontal, 14).padding(.vertical, 12)
            .overlay(shape.stroke(Palette.line, lineWidth: 1))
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
                .font(.kcCallout).foregroundStyle(Palette.mute).padding(.top, 4)
        }
        .frame(maxWidth: .infinity)
        .padding(.top, vaultEmpty && !searching ? 40 : 72)
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
    }
}

// MARK: - Overlays

/// The "New item" button, over the bottom of a list.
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
                .shadow(color: .black.opacity(0.35), radius: 8, y: 4)
        }
        .buttonStyle(.plain)
        .keyboardShortcut(shortcut ? KeyboardShortcut("n", modifiers: .command) : nil)
        .padding(20)
        .accessibilityLabel(L("home_new_item"))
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
                    .padding(.bottom, 92)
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
                        Text(L("ios_banner_autofill_text")).font(.kcCaption).foregroundStyle(Palette.dim)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    Image(systemName: "chevron.right").foregroundStyle(look.accentText)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            Button(action: onDismiss) {
                Image(systemName: "xmark").font(.system(size: 12, weight: .semibold)).foregroundStyle(Palette.mute)
                    .frame(width: 28, height: 28)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(L("ios_dismiss"))
        }
        .padding(16)
        .background(shape.fill(look.accent.opacity(0.14)))
        .overlay(shape.stroke(look.accent.opacity(0.35), lineWidth: 1))
        .padding(.horizontal, 4)
        .padding(.bottom, 6)
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets(top: 4, leading: 8, bottom: 0, trailing: 8))
    }
}
