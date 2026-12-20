import SwiftUI
import KeycoveCore

// Small pieces the screens of every area share (Android's `ItemLook.kt`). Cards come from `CardArt.swift`:
// `CardTile(colors:network:size:)`.

/// The desktop's kind icons, by `KindInfo.glyph`.
func glyphSymbol(_ glyph: String) -> String {
    switch glyph {
    case "User": return "person"
    case "Card": return "creditcard"
    case "Identity": return "person.text.rectangle"
    case "Note": return "doc.text"
    case "Clock": return "clock"
    case "Passkey": return "person.badge.key"
    case "File": return "doc"
    case "Server": return "server.rack"
    case "Terminal": return "terminal"
    case "Wallet": return "wallet.pass"
    case "Code": return "curlybraces"
    case "License": return "checkmark.seal"
    case "Wifi": return "wifi"
    case "Certificate": return "checkmark.shield"
    default: return "tag"
    }
}

/// Icons for the custom field kinds (`FieldKindInfo.key`).
func fieldKindSymbol(_ key: String) -> String {
    switch key {
    case "hidden": return "asterisk"
    case "multiline": return "text.alignleft"
    case "multiline_hidden": return "lock"
    case "url": return "link"
    case "email": return "at"
    case "phone": return "phone"
    default: return "textformat"
    }
}

/// One quiet square for every item without a picture, as on the desktop: no colour per kind.
private struct PlainTile<Content: View>: View {
    let size: CGFloat
    let content: Content

    init(size: CGFloat, @ViewBuilder content: () -> Content) {
        self.size = size
        self.content = content()
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: size * 0.28, style: .continuous)
        ZStack { content }
            .frame(width: size, height: size)
            .background(shape.fill(Color.white.opacity(0.05)))
            .overlay(shape.stroke(Palette.line, lineWidth: 1))
    }
}

/// The desktop's monogram: the title's first letter on a plain tile.
struct Monogram: View {
    /// The title's first letter or digit, as every app picks it (`Item.initial`); nil when it has none.
    let initial: String?
    let size: CGFloat

    var body: some View {
        PlainTile(size: size) {
            Text(initial ?? "?")
                .font(.geist(size * 0.42, .semibold))
                .foregroundStyle(Palette.dim)
        }
    }
}

/// A kind's icon on the same kind of tile (for the kinds kept as named values).
struct GlyphTile: View {
    let glyph: String
    let size: CGFloat

    var body: some View {
        PlainTile(size: size) {
            Image(systemName: glyphSymbol(glyph)).font(.system(size: size * 0.46)).foregroundStyle(Palette.dim)
        }
    }
}

/// The item's picture, as on the desktop: a card's thumbnail, a kind tile, or a monogram.
/// The vault's description of each kind, asked of it once: a list asks for it on every row it draws.
enum KindInfoCache {
    private static var known: [String: KindInfo?] = [:]
    private static let lock = NSLock()

    static func info(_ kind: String) -> KindInfo? {
        lock.lock()
        defer { lock.unlock() }
        if let found = known[kind] { return found }
        let info = KeycoveCore.kindInfo(kind: kind)
        known[kind] = info
        return info
    }
}

struct ItemBadge: View {
    let item: Item
    let size: CGFloat

    var body: some View {
        if item.kind == "card", let card = item.card {
            // The mark by the network's key (the stored name only for a network the library doesn't know).
            CardTile(colors: card.colors, network: card.networkKey ?? card.network, size: size)
        } else if let info = KindInfoCache.info(item.kind), info.hasValues || item.kind == "document" {
            GlyphTile(glyph: info.glyph, size: size)
        } else {
            Monogram(initial: item.initial, size: size)
        }
    }
}

/// A selectable chip (choices, card type, kind picker).
struct ChoiceChip: View {
    let text: String
    let selected: Bool
    var symbol: String?
    let action: () -> Void
    @Environment(\.look) private var look

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 10, style: .continuous)
        Button(action: action) {
            HStack(spacing: 6) {
                if let symbol {
                    Image(systemName: symbol).font(.system(size: 14)).foregroundStyle(selected ? look.accentText : Palette.mute)
                }
                Text(text).font(.kcButton).foregroundStyle(selected ? Palette.text : Palette.dim)
            }
            .padding(.horizontal, 14).padding(.vertical, 9)
            .frame(minHeight: 40)
            .glass(shape, tint: selected ? look.accent : nil)
            .overlay(shape.strokeBorder(selected ? look.accent : Color.clear, lineWidth: 1))
        }
        .buttonStyle(.plain)
    }
}

/// A small coloured status pill (certificate validity, key check).
struct StatusChip: View {
    let text: String
    let color: Color
    var symbol: String?

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 8, style: .continuous)
        HStack(spacing: 5) {
            if let symbol { Image(systemName: symbol).font(.system(size: 11)) }
            Text(text).font(.kcLabel)
        }
        .foregroundStyle(color)
        .padding(.horizontal, 8).padding(.vertical, 4)
        .background(shape.fill(color.opacity(0.12)))
        .overlay(shape.stroke(color.opacity(0.35), lineWidth: 1))
    }
}

/// A coloured note across the screen (card expiry, save errors).
struct Banner: View {
    let text: String
    let color: Color
    var symbol: String?

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        HStack(alignment: .top, spacing: 10) {
            if let symbol { Image(systemName: symbol).font(.system(size: 16)).foregroundStyle(color) }
            Text(text).font(.kcCallout).foregroundStyle(color).frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 14).padding(.vertical, 11)
        .background(shape.fill(color.opacity(0.10)))
        .overlay(shape.stroke(color.opacity(0.35), lineWidth: 1))
    }
}

// MARK: - Text helpers

/// "3 min ago", in the device's language.
func relativeTime(_ ms: Int64) -> String {
    let formatter = RelativeDateTimeFormatter()
    formatter.unitsStyle = .short
    return formatter.localizedString(for: Date(timeIntervalSince1970: Double(ms) / 1000), relativeTo: Date())
}
