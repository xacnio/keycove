import SwiftUI

// What the settings pages are built from: a scrolling page, groups of rows in a panel, rows with a coloured symbol, a switch row.
// (Android's `settings/SettingsKit.kt`.)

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
            VStack(alignment: .leading, spacing: 22) { content }
                .padding(16)
                .padding(.bottom, 24)
                .readableWidth()
        }
        .scrollDismissesKeyboard(.interactively)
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
        Text(text).font(.kcCallout).foregroundStyle(Palette.dim).frame(maxWidth: .infinity, alignment: .leading)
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
            if let note { Note(text: note, color: Palette.mute) }
        }
    }
}

/// Like `PrefGroup`, red: for what can't be undone.
struct PrefDangerGroup<Content: View>: View {
    let label: String
    private let content: Content

    init(_ label: String, @ViewBuilder content: () -> Content) {
        self.label = label
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label.uppercased())
                .font(.kcLabel).tracking(1).foregroundStyle(Palette.danger.opacity(0.85))
                .padding(.leading, 4).padding(.top, 4).padding(.bottom, 2)
            Panel { content }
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
    let symbol: String
    let tint: Color
    var titleColor: Color = Palette.text
    var enabled = true
    var action: (() -> Void)?
    private let trailing: Trailing

    init(
        title: String, subtitle: String? = nil, detail: String? = nil, detailColor: Color = Palette.mute,
        symbol: String, tint: Color, titleColor: Color = Palette.text, enabled: Bool = true,
        action: (() -> Void)? = nil, @ViewBuilder trailing: () -> Trailing
    ) {
        self.title = title
        self.subtitle = subtitle
        self.detail = detail
        self.detailColor = detailColor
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
        HStack(spacing: 14) {
            Image(systemName: symbol)
                .font(.system(size: 15, weight: .medium))
                .foregroundStyle(tint)
                .frame(width: 32, height: 32)
                .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(tint.opacity(0.15)))
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.kcBodyMedium).foregroundStyle(enabled ? titleColor : Palette.mute)
                if let subtitle {
                    Text(subtitle).font(.kcCaption).foregroundStyle(Palette.mute).multilineTextAlignment(.leading)
                }
                if let detail {
                    Text(detail).font(.kcCaption).foregroundStyle(detailColor).multilineTextAlignment(.leading)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            trailing
        }
        .padding(.horizontal, 16).padding(.vertical, 12)
        .frame(minHeight: 60)
        .contentShape(Rectangle())
    }
}

extension PrefRow where Trailing == EmptyView {
    init(
        title: String, subtitle: String? = nil, detail: String? = nil, detailColor: Color = Palette.mute,
        symbol: String, tint: Color, titleColor: Color = Palette.text, enabled: Bool = true, action: (() -> Void)? = nil
    ) {
        self.init(
            title: title, subtitle: subtitle, detail: detail, detailColor: detailColor, symbol: symbol, tint: tint,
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
            HStack(spacing: 14) {
                Image(systemName: symbol)
                    .font(.system(size: 15, weight: .medium))
                    .foregroundStyle(tint)
                    .frame(width: 32, height: 32)
                    .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(tint.opacity(0.15)))
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.kcBodyMedium).foregroundStyle(Palette.text)
                    if let subtitle {
                        Text(subtitle).font(.kcCaption).foregroundStyle(Palette.mute).multilineTextAlignment(.leading)
                    }
                }
            }
        }
        .tint(look.accent)
        .padding(.horizontal, 16).padding(.vertical, 12)
        .frame(minHeight: 60)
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
