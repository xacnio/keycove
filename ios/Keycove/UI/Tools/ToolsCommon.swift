import SwiftUI

// Small pieces the tool screens share (Android's `ToolsCommon.kt`). Everything here is prefixed `Tools`
// so it never meets another area's helpers.

/// The meter colour for a 0 – 4 strength score, as the desktop draws it.
func toolsScoreColor(_ score: Int) -> Color {
    if score <= 1 { return Palette.danger }
    if score == 2 { return Palette.warn }
    return Palette.success
}

/// A screen with a title and scrolling content, the way Android's `FormScreen` lays it out. With `scrolls: false` the
/// content fills the screen instead and lays itself out in it.
struct ToolsForm<Content: View>: View {
    let title: String
    private let scrolls: Bool
    private let content: Content

    init(_ title: String, scrolls: Bool = true, @ViewBuilder content: () -> Content) {
        self.title = title
        self.scrolls = scrolls
        self.content = content()
    }

    var body: some View {
        Group {
            if scrolls {
                ScrollView {
                    VStack(alignment: .leading, spacing: 14) {
                        content
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 20)
                    .padding(.top, 8)
                    .padding(.bottom, 32)
                    .readableWidth()
                }
                .dismissesKeyboardOnScroll()
            } else {
                VStack(alignment: .leading, spacing: 14) {
                    content
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                .padding(.horizontal, 20)
                .padding(.top, 8)
                .padding(.bottom, 16)
                .readableWidth()
            }
        }
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .keycoveScreen()
    }
}

/// A thin bar filled to `fraction` (0 – 1).
struct ToolsMeter: View {
    let fraction: Double
    let color: Color

    var body: some View {
        GeometryReader { proxy in
            ZStack(alignment: .leading) {
                Capsule().fill(Palette.line)
                Capsule().fill(color).frame(width: proxy.size.width * CGFloat(min(max(fraction, 0), 1)))
            }
        }
        .frame(height: 4)
    }
}

/// A pill to pick one of a few values.
struct ToolsChoice: View {
    let text: String
    let selected: Bool
    var mono = false
    let action: () -> Void
    @Environment(\.look) private var look

    var body: some View {
        Button(action: action) {
            Text(text)
                .font(mono ? .geistMono(15) : .kcButton)
                .foregroundStyle(selected ? Palette.text : Palette.dim)
                .padding(.horizontal, 14).padding(.vertical, 8)
                .glass(Capsule(), tint: selected ? look.accent : nil)
                .overlay(Capsule().strokeBorder(selected ? look.accent.opacity(0.6) : Color.clear, lineWidth: 1))
        }
        .buttonStyle(.plain)
    }
}

/// A whole-row switch with a title and an optional hint under it.
struct ToolsSwitchRow: View {
    let title: String
    let isOn: Bool
    var hint: String?
    var enabled = true
    let onChange: (Bool) -> Void
    @Environment(\.look) private var look

    var body: some View {
        Toggle(isOn: Binding(get: { isOn }, set: { onChange($0) })) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.kcBody).foregroundStyle(enabled ? Palette.text : Palette.mute)
                if let hint { Text(hint).font(.kcCaption).foregroundStyle(Palette.mute) }
            }
        }
        .tint(look.accent)
        .disabled(!enabled)
        .padding(.horizontal, 16).padding(.vertical, 12)
    }
}

/// An outlined secondary button with an optional icon.
struct ToolsSecondaryButton: View {
    let title: String
    var symbol: String?
    var color: Color = Palette.text
    var enabled = true
    let action: () -> Void

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: fieldRadius, style: .continuous)
        Button(action: action) {
            HStack(spacing: 8) {
                if let symbol { Image(systemName: symbol).font(.system(size: 16)) }
                Text(title).font(.kcButton).lineLimit(1)
            }
            .foregroundStyle(enabled ? color : Palette.mute)
            .frame(maxWidth: .infinity)
            .padding(.horizontal, 16)
            .frame(height: 48)
            .glass(shape)
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
    }
}

/// A thin rule between rows of a panel, indented as Android's.
struct ToolsRule: View {
    var body: some View {
        Rectangle().fill(Palette.line).frame(height: 1).padding(.horizontal, 16)
    }
}

/// A small coloured pill (an issue, a breach count).
struct ToolsChip: View {
    let text: String
    let color: Color

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 6, style: .continuous)
        Text(text)
            .font(.geist(11.5, .medium, relativeTo: .caption2))
            .foregroundStyle(color)
            .padding(.horizontal, 7).padding(.vertical, 3)
            .background(shape.fill(color.opacity(0.1)))
            .overlay(shape.stroke(color.opacity(0.3), lineWidth: 1))
    }
}

/// The big icon, title and text at the top of an empty or locked state.
struct ToolsHero: View {
    let symbol: String
    var tint: Color
    let title: String
    let text: String

    var body: some View {
        VStack(spacing: 8) {
            let shape = RoundedRectangle(cornerRadius: 16, style: .continuous)
            Image(systemName: symbol)
                .font(.system(size: 26))
                .foregroundStyle(tint)
                .frame(width: 56, height: 56)
                .background(shape.fill(Palette.raised))
                .overlay(shape.stroke(Palette.line, lineWidth: 1))
            Text(title).font(.kcTitle).multilineTextAlignment(.center)
            Text(text).font(.kcCallout).foregroundStyle(Palette.dim).multilineTextAlignment(.center)
        }
        .frame(maxWidth: .infinity)
        .padding(.top, 12).padding(.bottom, 4)
    }
}

/// Views side by side, wrapping onto the next line when the row is full (Android's `FlowRow`).
struct ToolsFlow<Content: View>: View {
    var spacing: CGFloat = 6
    private let content: Content

    init(spacing: CGFloat = 6, @ViewBuilder content: () -> Content) {
        self.spacing = spacing
        self.content = content()
    }

    var body: some View {
        if #available(iOS 16.0, *) {
            ToolsFlowLayout(spacing: spacing) { content }
        } else {
            LegacyFlow(spacing: spacing, lineSpacing: spacing) { content }
        }
    }
}

@available(iOS 16.0, *)
private struct ToolsFlowLayout: Layout {
    var spacing: CGFloat = 6

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        arrange(width: proposal.width ?? .infinity, subviews: subviews).size
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let result = arrange(width: bounds.width, subviews: subviews)
        for (index, origin) in result.origins.enumerated() {
            subviews[index].place(at: CGPoint(x: bounds.minX + origin.x, y: bounds.minY + origin.y), proposal: .unspecified)
        }
    }

    private func arrange(width: CGFloat, subviews: Subviews) -> (origins: [CGPoint], size: CGSize) {
        var origins: [CGPoint] = []
        var x: CGFloat = 0
        var y: CGFloat = 0
        var rowHeight: CGFloat = 0
        var widest: CGFloat = 0
        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if x > 0, x + size.width > width {
                x = 0
                y += rowHeight + spacing
                rowHeight = 0
            }
            origins.append(CGPoint(x: x, y: y))
            x += size.width + spacing
            rowHeight = max(rowHeight, size.height)
            widest = max(widest, x - spacing)
        }
        return (origins, CGSize(width: widest, height: y + rowHeight))
    }
}

/// A plural text whose other placeholders follow the count: `toolsPlural("tools_emails_checked_found", 3, 1)`.
func toolsPlural(_ key: String, _ count: Int, _ more: CVarArg...) -> String {
    String(format: NSLocalizedString(key, comment: ""), locale: Locale.current, arguments: [count as CVarArg] + more)
}

/// A whole number with the device's digit grouping.
func toolsNumber(_ value: Int64) -> String {
    let formatter = NumberFormatter()
    formatter.numberStyle = .decimal
    return formatter.string(from: NSNumber(value: value)) ?? String(value)
}
