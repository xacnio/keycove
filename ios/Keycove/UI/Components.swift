import SwiftUI
import UIKit

let cardRadius: CGFloat = 16
let fieldRadius: CGFloat = 12

// MARK: - Buttons

/// The gradient button for the one main action of a screen.
struct PrimaryButton: View {
    let title: String
    var busy = false
    var enabled = true
    let action: () -> Void
    @Environment(\.look) private var look

    private var active: Bool { enabled && !busy }

    var body: some View {
        Button(action: action) {
            ZStack {
                if busy {
                    ProgressView().tint(.white)
                } else {
                    Text(title).font(.kcButton)
                }
            }
            .frame(maxWidth: .infinity)
            .frame(height: 52)
            .foregroundStyle(active ? Color.white : Palette.mute)
            .background(
                RoundedRectangle(cornerRadius: fieldRadius, style: .continuous)
                    .fill(active ? AnyShapeStyle(look.gradient) : AnyShapeStyle(Palette.raised))
            )
        }
        .buttonStyle(.plain)
        .disabled(!active)
    }
}

/// A text button for a secondary action.
struct QuietButton: View {
    let title: String
    var color: Color?
    let action: () -> Void
    @Environment(\.look) private var look

    init(_ title: String, color: Color? = nil, action: @escaping () -> Void) {
        self.title = title
        self.color = color
        self.action = action
    }

    var body: some View {
        Button(action: action) {
            Text(title).font(.kcButton).foregroundStyle(color ?? look.accentText)
                .padding(.vertical, 8).padding(.horizontal, 6)
        }
        .buttonStyle(.plain)
    }
}

// MARK: - Panels

/// A rounded panel holding related rows.
struct Panel<Content: View>: View {
    private let content: Content

    init(@ViewBuilder _ content: () -> Content) {
        self.content = content()
    }

    var body: some View {
        VStack(spacing: 0) { content }
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: cardRadius, style: .continuous).fill(Palette.surface.opacity(0.85))
            )
            .overlay(
                RoundedRectangle(cornerRadius: cardRadius, style: .continuous).stroke(Palette.line, lineWidth: 1)
            )
            .clipShape(RoundedRectangle(cornerRadius: cardRadius, style: .continuous))
    }
}

/// A thin line between the rows of a panel.
struct RowDivider: View {
    var body: some View {
        Rectangle().fill(Palette.line).frame(height: 1)
    }
}

struct SectionLabel: View {
    let text: String

    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text.uppercased())
            .font(.kcLabel)
            .tracking(1)
            .foregroundStyle(Palette.mute)
            .padding(.leading, 4)
            .padding(.top, 4)
            .padding(.bottom, 2)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// An error or hint line under a field.
struct Note: View {
    let text: String
    var color: Color = Palette.dim

    var body: some View {
        Text(text).font(.kcCaption).foregroundStyle(color).frame(maxWidth: .infinity, alignment: .leading)
    }
}

// MARK: - Fields

/// A text field in Keycove's look: the label above, the value below, an eye for secrets.
struct KcField: View {
    let label: String
    @Binding var text: String
    var secret = false
    var mono = false
    var multiline = false
    var keyboard: UIKeyboardType = .default
    var contentType: UITextContentType?
    var capitalization: TextInputAutocapitalization = .never
    var error: String?
    var submitLabel: SubmitLabel = .next
    var onSubmit: (() -> Void)?

    @State private var shown = false
    @FocusState private var focused: Bool
    @Environment(\.look) private var look

    private var font: Font { mono ? .geistMono(16) : .kcBody }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            VStack(alignment: .leading, spacing: 3) {
                Text(label).font(.kcCaption).foregroundStyle(focused ? look.accentText : Palette.mute)
                HStack(spacing: 8) {
                    input
                    if secret {
                        Button {
                            shown.toggle()
                        } label: {
                            Image(systemName: shown ? "eye.slash" : "eye").foregroundStyle(Palette.dim)
                        }
                        .accessibilityLabel(L(shown ? "hide" : "show"))
                    }
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .background(RoundedRectangle(cornerRadius: fieldRadius, style: .continuous).fill(Palette.field))
            .overlay(
                RoundedRectangle(cornerRadius: fieldRadius, style: .continuous)
                    .stroke(error != nil ? Palette.danger : (focused ? look.accent : Palette.line), lineWidth: 1)
            )
            .contentShape(Rectangle())
            .onTapGesture { focused = true }
            if let error {
                Note(text: error, color: Palette.danger)
            }
        }
    }

    @ViewBuilder private var input: some View {
        Group {
            if secret && !shown {
                SecureField("", text: $text)
            } else if multiline {
                TextField("", text: $text, axis: .vertical).lineLimit(3...10)
            } else {
                TextField("", text: $text)
            }
        }
        .font(font)
        .foregroundStyle(Palette.text)
        .keyboardType(keyboard)
        .textContentType(contentType)
        .textInputAutocapitalization(capitalization)
        .autocorrectionDisabled()
        .focused($focused)
        .submitLabel(submitLabel)
        .onSubmit { onSubmit?() }
    }
}

// MARK: - Tiles and meters

/// A coloured square with an initial or a symbol, for an item.
struct ItemTile: View {
    let title: String
    let kind: String
    var size: CGFloat = 42
    var symbol: String?

    var body: some View {
        let hue = tileHue(kind: kind, title: title)
        ZStack {
            RoundedRectangle(cornerRadius: size * 0.28, style: .continuous)
                .fill(LinearGradient(colors: [hue, hue.opacity(0.65)], startPoint: .topLeading, endPoint: .bottomTrailing))
            if let symbol {
                Image(systemName: symbol).font(.system(size: size * 0.46, weight: .semibold)).foregroundStyle(.white)
            } else {
                Text(initial).font(.geist(size * 0.42, .semibold)).foregroundStyle(.white)
            }
        }
        .frame(width: size, height: size)
    }

    private var initial: String {
        title.trimmingCharacters(in: .whitespaces).first.map { String($0).uppercased() } ?? "?"
    }
}

private let tileHues: [Color] = [
    Color(rgb: 0x7262FF), Color(rgb: 0x2E9BFF), Color(rgb: 0x14B8A6), Color(rgb: 0x22C55E),
    Color(rgb: 0xF59E0B), Color(rgb: 0xF97316), Color(rgb: 0xEC4899), Color(rgb: 0xEF4444), Color(rgb: 0x8B5CF6),
]

/// The tile colour of an item, the same on every platform (Kotlin's `String.hashCode` of the lowercase title).
func tileHue(kind: String, title: String) -> Color {
    switch kind {
    case "card": return Color(rgb: 0x2E9BFF)
    case "identity": return Color(rgb: 0x14B8A6)
    case "note": return Color(rgb: 0xF59E0B)
    case "authenticator": return Color(rgb: 0x22C55E)
    case "wifi": return Color(rgb: 0x06B6D4)
    default:
        var hash: Int32 = 0
        for unit in title.lowercased().utf16 { hash = hash &* 31 &+ Int32(unit) }
        return tileHues[Int(hash & 0x7fffffff) % tileHues.count]
    }
}

/// The SF Symbol of an item kind.
func kindSymbol(_ kind: String) -> String {
    switch kind {
    case "login": return "key.horizontal.fill"
    case "card": return "creditcard.fill"
    case "identity": return "person.text.rectangle.fill"
    case "note": return "note.text"
    case "authenticator": return "timer"
    case "passkey": return "person.badge.key.fill"
    case "document": return "doc.fill"
    case "server": return "server.rack"
    case "ssh_key": return "terminal.fill"
    case "wallet": return "wallet.pass.fill"
    case "api_key": return "curlybraces"
    case "license": return "checkmark.seal.fill"
    case "wifi": return "wifi"
    case "certificate": return "checkmark.shield.fill"
    default: return "tag.fill"
    }
}

/// The countdown around a one-time code.
struct CountdownRing: View {
    let fraction: Double
    var low = false
    var size: CGFloat = 22
    @Environment(\.look) private var look

    var body: some View {
        ZStack {
            Circle().stroke(Palette.line, lineWidth: 2.5)
            Circle()
                .trim(from: 0, to: CGFloat(min(max(fraction, 0), 1)))
                .stroke(low ? Palette.danger : look.accent, style: StrokeStyle(lineWidth: 2.5, lineCap: .round))
                .rotationEffect(.degrees(-90))
        }
        .frame(width: size, height: size)
    }
}

/// 0 – 4, as the vault rates passwords.
struct StrengthBar: View {
    let level: Int

    private var spec: (Color, String) {
        switch level {
        case 0: return (Palette.danger, "strength_very_weak")
        case 1: return (Palette.danger, "strength_weak")
        case 2: return (Palette.warn, "strength_fair")
        case 3: return (Palette.success, "strength_strong")
        default: return (Palette.success, "strength_very_strong")
        }
    }

    var body: some View {
        HStack(spacing: 10) {
            HStack(spacing: 4) {
                ForEach(0..<5, id: \.self) { step in
                    Capsule().fill(step <= level ? spec.0 : Palette.line).frame(height: 4)
                }
            }
            Text(L(spec.1)).font(.kcLabel).foregroundStyle(spec.0)
        }
    }
}

// MARK: - Toast and clipboard

/// A short message at the bottom of the screen.
@MainActor
final class Toaster: ObservableObject {
    static let shared = Toaster()
    @Published private(set) var message: String?
    private var hide: Task<Void, Never>?

    func show(_ text: String) {
        message = text
        hide?.cancel()
        hide = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 1_800_000_000)
            if !Task.isCancelled { self?.message = nil }
        }
    }
}

struct ToastHost: ViewModifier {
    @ObservedObject private var toaster = Toaster.shared

    func body(content: Content) -> some View {
        content.overlay(alignment: .bottom) {
            if let message = toaster.message {
                Text(message)
                    .font(.kcCallout)
                    .foregroundStyle(Palette.text)
                    .padding(.horizontal, 16).padding(.vertical, 10)
                    .background(Capsule().fill(Palette.raised))
                    .overlay(Capsule().stroke(Palette.line, lineWidth: 1))
                    .padding(.bottom, 28)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                    .allowsHitTesting(false)
            }
        }
        .animation(.easeOut(duration: 0.2), value: toaster.message)
    }
}

enum Clipboard {
    /// Copies. A secret stays on this device only (no Universal Clipboard) and the system clears it after 30 seconds.
    @MainActor
    static func copy(_ text: String, secret: Bool, toast: Bool = true) {
        if secret {
            UIPasteboard.general.setItems(
                [["public.utf8-plain-text": text]],
                options: [.localOnly: true, .expirationDate: Date().addingTimeInterval(30)]
            )
        } else {
            UIPasteboard.general.string = text
        }
        UINotificationFeedbackGenerator().notificationOccurred(.success)
        if toast { Toaster.shared.show(L("copied")) }
    }
}

/// A centred column for short screens (setup, empty states).
struct Centered<Content: View>: View {
    private let content: Content

    init(@ViewBuilder _ content: () -> Content) {
        self.content = content()
    }

    var body: some View {
        VStack(spacing: 14) { content }
            .multilineTextAlignment(.center)
            .padding(24)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
