import SwiftUI

// What the settings pages are built from: a scrolling page, groups of rows in a glass panel, rows with a plain symbol, a
// switch row, footnotes under panels. (Android's `settings/SettingsKit.kt`.) Like the iPhone's own Settings: one line per
// row, a short value at its end; one tone for every symbol, so the titles lead; only what can't be undone is red.

/// The few type sizes of the settings, a step under the rest of the app: lists of options read best small and even.
enum PrefFont {
    static let title = Font.geist(16, .regular, relativeTo: .body)
    static let subtitle = Font.geist(13, .regular, relativeTo: .caption)
    static let value = Font.geist(15, .regular, relativeTo: .callout)
    static let intro = Font.geist(13, .regular, relativeTo: .footnote)
}

/// The symbol at the start of a row: plain and large, no box behind it, in the dim tone; red only for danger.
struct PrefSymbol: View {
    let name: String
    let tint: Color

    static let width: CGFloat = 30

    var body: some View {
        Image(systemName: name)
            .font(.system(size: 21, weight: .regular))
            .foregroundStyle(tint == Palette.danger ? Palette.danger : Palette.dim)
            .frame(width: Self.width, height: 28)
    }
}

/// Between rows of a panel, starting where the titles start so the symbols stand in a column.
struct PrefDivider: View {
    var body: some View {
        Rectangle().fill(Palette.line).frame(height: 1).padding(.leading, 14 + PrefSymbol.width + 12)
    }
}

/// What explains a panel, under it, right on the backdrop: small, in the brighter tone with a soft shadow.
struct PrefFootnote: View {
    let text: String
    var color: Color = Palette.onBackdropText

    init(_ text: String, color: Color = Palette.onBackdropText) {
        self.text = text
        self.color = color
    }

    var body: some View {
        Text(text)
            .font(PrefFont.intro)
            .foregroundStyle(color)
            .onBackdrop()
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 6)
    }
}

/// A settings page: its title in the bar, its content in a scrolling column.
struct PrefPage<Content: View>: View {
    let title: String
    private let content: Content

    init(title: String, @ViewBuilder content: () -> Content) {
        self.title = title
        self.content = content()
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) { content }
                .padding(16)
                .padding(.bottom, 24)
                .readableWidth()
        }
        .dismissesKeyboardOnScroll()
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .keycoveScreen()
    }
}

/// The line under a page's title that says what the page is for.
struct PrefIntro: View {
    let text: String

    init(_ text: String) { self.text = text }

    var body: some View {
        PrefFootnote(text)
    }
}

/// A labelled panel of rows with an optional note under it.
struct PrefGroup<Content: View>: View {
    var label: String?
    var note: String?
    private let content: Content

    init(_ label: String? = nil, note: String? = nil, @ViewBuilder content: () -> Content) {
        self.label = label
        self.note = note
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let label { SectionLabel(label) }
            Panel { content }
            if let note { PrefFootnote(note) }
        }
    }
}

/// Like `PrefGroup`, red: for what can't be undone.
struct PrefDangerGroup<Content: View>: View {
    let label: String
    var note: String?
    private let content: Content

    init(_ label: String, note: String? = nil, @ViewBuilder content: () -> Content) {
        self.label = label
        self.note = note
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            SectionLabel(label, color: Palette.danger)
            Panel { content }
            if let note { PrefFootnote(note) }
        }
    }
}

struct PrefChevron: View {
    var body: some View {
        Image(systemName: "chevron.right").font(.system(size: 13, weight: .semibold)).foregroundStyle(Palette.mute)
    }
}

/// A row of a panel: a tinted symbol, a title with a line or two under it, and whatever sits at the end.
/// With an `action` the whole row is a button.
struct PrefRow<Trailing: View>: View {
    let title: String
    var subtitle: String?
    var detail: String?
    var detailColor: Color = Palette.mute
    /// A short value at the row's end, before what trails it, on one line ("On", "Version 0.1.0").
    var value: String?
    var valueColor: Color = Palette.dim
    let symbol: String
    let tint: Color
    var titleColor: Color = Palette.text
    var enabled = true
    var action: (() -> Void)?
    private let trailing: Trailing

    init(
        title: String, subtitle: String? = nil, detail: String? = nil, detailColor: Color = Palette.mute,
        value: String? = nil, valueColor: Color = Palette.dim,
        symbol: String, tint: Color, titleColor: Color = Palette.text, enabled: Bool = true,
        action: (() -> Void)? = nil, @ViewBuilder trailing: () -> Trailing
    ) {
        self.title = title
        self.subtitle = subtitle
        self.detail = detail
        self.detailColor = detailColor
        self.value = value
        self.valueColor = valueColor
        self.symbol = symbol
        self.tint = tint
        self.titleColor = titleColor
        self.enabled = enabled
        self.action = action
        self.trailing = trailing()
    }

    var body: some View {
        if let action {
            Button(action: action) { row }.buttonStyle(.plain).disabled(!enabled)
        } else {
            row
        }
    }

    private var row: some View {
        HStack(spacing: 12) {
            PrefSymbol(name: symbol, tint: tint)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(PrefFont.title).foregroundStyle(enabled ? titleColor : Palette.mute)
                    .lineLimit(value == nil ? 2 : 1)
                if let subtitle {
                    Text(subtitle).font(PrefFont.subtitle).foregroundStyle(Palette.dim).multilineTextAlignment(.leading)
                }
                if let detail {
                    Text(detail).font(PrefFont.subtitle).foregroundStyle(detailColor).multilineTextAlignment(.leading)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .layoutPriority(1)
            if let value {
                Text(value).font(PrefFont.value).foregroundStyle(valueColor).lineLimit(1).truncationMode(.tail)
            }
            trailing
        }
        .padding(.horizontal, 14).padding(.vertical, 10)
        .frame(minHeight: 52)
        .contentShape(Rectangle())
    }
}

extension PrefRow where Trailing == EmptyView {
    init(
        title: String, subtitle: String? = nil, detail: String? = nil, detailColor: Color = Palette.mute,
        value: String? = nil, valueColor: Color = Palette.dim,
        symbol: String, tint: Color, titleColor: Color = Palette.text, enabled: Bool = true, action: (() -> Void)? = nil
    ) {
        self.init(
            title: title, subtitle: subtitle, detail: detail, detailColor: detailColor, value: value, valueColor: valueColor,
            symbol: symbol, tint: tint,
            titleColor: titleColor, enabled: enabled, action: action
        ) { EmptyView() }
    }
}

/// A row with a switch at its end.
struct PrefSwitchRow: View {
    let title: String
    var subtitle: String?
    let symbol: String
    let tint: Color
    @Binding var isOn: Bool
    @Environment(\.look) private var look

    var body: some View {
        Toggle(isOn: $isOn) {
            HStack(spacing: 12) {
                PrefSymbol(name: symbol, tint: tint)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(PrefFont.title).foregroundStyle(Palette.text)
                    if let subtitle {
                        Text(subtitle).font(PrefFont.subtitle).foregroundStyle(Palette.dim).multilineTextAlignment(.leading)
                    }
                }
            }
        }
        .tint(look.accent)
        .padding(.horizontal, 14).padding(.vertical, 10)
        .frame(minHeight: 52)
    }
}

/// The colours the settings groups wear, as Android's `Hue`.
enum PrefHue {
    static let autofill = Color(rgb: 0x5ED8F0)
    static let security = Color(rgb: 0x3DD68C)
    static let sync = Color(rgb: 0x6AA7FF)
    static let appearance = Color(rgb: 0xEC4899)
    static let tools = Color(rgb: 0xF5B83D)
    static let app = Color(rgb: 0x9A9AB5)
}
