// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import UIKit.UIGestureRecognizerSubclass
import UIKit
import KeycoveCore

/// Newer SF Symbols with fallbacks: an unknown name draws nothing on older iOS.
enum Symbols {
    static func newer(_ name: String, or fallback: String) -> String {
        UIImage(systemName: name) != nil ? name : fallback
    }

    static let sync = newer("arrow.triangle.2.circlepath.icloud", or: "arrow.triangle.2.circlepath")
    static let autofill = newer("key.viewfinder", or: "key.fill")
    static let masterPassword = newer("key.horizontal", or: "key")
}

let cardRadius: CGFloat = 16
let fieldRadius: CGFloat = 12

// MARK: - Buttons

struct PrimaryButton: View {
    let title: String
    var busy = false
    var enabled = true
    let action: () -> Void
    @Environment(\.look) private var look

    private var active: Bool { enabled && !busy }

    var body: some View {
        Button(action: { if active { action() } }) {
            ZStack {
                if busy {
                    ProgressView().tint(.white)
                } else {
                    Text(title).font(.kcButton)
                }
            }
            .frame(maxWidth: .infinity)
            .frame(height: 52)
            .foregroundStyle(active ? Color.white : Palette.dim)
            .primaryButtonFace(active: active, gradient: look.gradient)
        }
        .buttonStyle(.plain)
        // Not `disabled`: that fades the whole button, glass and all, to pale grey on a light picture.
        .allowsHitTesting(active)
    }
}

extension View {
    @ViewBuilder
    fileprivate func primaryButtonFace(active: Bool, gradient: LinearGradient) -> some View {
        let shape = RoundedRectangle(cornerRadius: fieldRadius, style: .continuous)
        if active {
            background(shape.fill(gradient))
        } else {
            glass(shape)
        }
    }
}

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

struct Panel<Content: View>: View {
    private let content: Content

    init(@ViewBuilder _ content: () -> Content) {
        self.content = content()
    }

    var body: some View {
        VStack(spacing: 0) { content }
            .frame(maxWidth: .infinity, alignment: .leading)
            .clipShape(RoundedRectangle(cornerRadius: cardRadius, style: .continuous))
            .glass(RoundedRectangle(cornerRadius: cardRadius, style: .continuous))
    }
}

struct RowDivider: View {
    var body: some View {
        Rectangle().fill(Palette.line).frame(height: 1)
    }
}

/// Brighter than in-pane text, with a soft shadow, so it reads on bright pictures.
struct SectionLabel: View {
    let text: String
    var color: Color = Palette.onBackdropText

    init(_ text: String, color: Color = Palette.onBackdropText) {
        self.text = text
        self.color = color
    }

    var body: some View {
        Text(text.uppercased())
            .font(.kcLabel)
            .tracking(1)
            .foregroundStyle(color)
            .onBackdrop()
            .padding(.leading, 4)
            .padding(.top, 4)
            .padding(.bottom, 2)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct Note: View {
    let text: String
    var color: Color = Palette.dim

    var body: some View {
        Text(text).font(.kcCaption).foregroundStyle(color).frame(maxWidth: .infinity, alignment: .leading)
    }
}

// MARK: - Fields

private struct FieldGlass: ViewModifier {
    let focused: Bool
    let error: Bool
    @Environment(\.look) private var look

    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: fieldRadius, style: .continuous)
        content
            .glass(shape)
            .overlay {
                if error || focused {
                    shape.strokeBorder(error ? Palette.danger : look.accent, lineWidth: 1.5)
                }
            }
    }
}

extension View {
    func fieldGlass(focused: Bool, error: Bool = false) -> some View {
        modifier(FieldGlass(focused: focused, error: error))
    }
}

/// SwiftUI's `SubmitLabel` for plain fields, UIKit's for the secret one.
enum KcSubmit {
    case next, go, done

    var label: SubmitLabel {
        switch self {
        case .next: return .next
        case .go: return .go
        case .done: return .done
        }
    }

    var returnKey: UIReturnKeyType {
        switch self {
        case .next: return .next
        case .go: return .go
        case .done: return .done
        }
    }
}

/// Secrets use one UIKit field whose dots toggle (`SecretTextField`), so revealing never loses input.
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
    var submitLabel: KcSubmit = .next
    var onSubmit: (() -> Void)?
    var autofocus = false

    @State private var shown = false
    @FocusState private var plainFocused: Bool
    @State private var secretFocused = false
    @Environment(\.look) private var look

    private var font: Font { mono ? .geistMono(16) : .kcBody }
    private var focused: Bool { secret ? secretFocused : plainFocused }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            VStack(alignment: .leading, spacing: 3) {
                Text(label).font(.kcCaption).foregroundStyle(focused ? look.accentText : Palette.dim)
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
            .fieldGlass(focused: focused, error: error != nil)
            .contentShape(Rectangle())
            .onTapGesture { if secret { secretFocused = true } else { plainFocused = true } }
            if let error {
                Note(text: error, color: Palette.danger).onBackdrop()
            }
        }
        .task {
            guard autofocus else { return }
            // Wait for the screen to settle or the field won't take focus.
            try? await Task.sleep(nanoseconds: 350_000_000)
            if secret { secretFocused = true } else { plainFocused = true }
        }
    }

    @ViewBuilder private var input: some View {
        if secret {
            SecretTextField(
                text: $text,
                secure: !shown,
                font: .scaled(mono ? "GeistMono-Medium" : "Geist-Regular", size: 16),
                textColor: UIColor(Palette.text),
                tint: UIColor(look.accent),
                keyboard: keyboard,
                contentType: contentType,
                autocapitalization: .none,
                returnKey: submitLabel.returnKey,
                focused: $secretFocused,
                onSubmit: onSubmit
            )
            .frame(minHeight: 22)
        } else {
            plainInput
        }
    }

    @ViewBuilder private var plainInput: some View {
        Group {
            if multiline {
                GrowingTextField(text: $text, lines: 3...10)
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
        .focused($plainFocused)
        .submitLabel(submitLabel.label)
        .onSubmit { onSubmit?() }
    }
}

// MARK: - Tiles and meters

/// Colour and letter come from the core (`Item.tileColor`, `Item.initial`), same on every app.
struct ItemTile: View {
    let color: UInt32
    let initial: String?
    var size: CGFloat = 42
    var symbol: String?

    init(item: Item, size: CGFloat = 42, symbol: String? = nil) {
        self.init(color: item.tileColor, initial: item.initial, size: size, symbol: symbol)
    }

    init(color: UInt32, initial: String?, size: CGFloat = 42, symbol: String? = nil) {
        self.color = color
        self.initial = initial
        self.size = size
        self.symbol = symbol
    }

    var body: some View {
        let hue = Color(rgb: color)
        ZStack {
            RoundedRectangle(cornerRadius: size * 0.28, style: .continuous)
                .fill(LinearGradient(colors: [hue, hue.opacity(0.65)], startPoint: .topLeading, endPoint: .bottomTrailing))
            if let symbol {
                Image(systemName: symbol).font(.system(size: size * 0.46, weight: .semibold)).foregroundStyle(.white)
            } else {
                Text(initial ?? "?").font(.geist(size * 0.42, .semibold)).foregroundStyle(.white)
            }
        }
        .frame(width: size, height: size)
    }
}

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

struct StrengthBar: View {
    let rating: Rating

    private var color: Color {
        switch rating.score {
        case 0, 1: return Palette.danger
        case 2: return Palette.warn
        default: return Palette.success
        }
    }

    var body: some View {
        let level = Int(rating.score)
        HStack(spacing: 10) {
            HStack(spacing: 4) {
                ForEach(0..<5, id: \.self) { step in
                    Capsule().fill(step <= level ? color : Palette.line).frame(height: 4)
                }
            }
            Text(rating.label).font(.kcLabel).foregroundStyle(color)
        }
    }
}

// MARK: - Toast and clipboard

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
    @MainActor private static var wipe: Task<Void, Never>?

    /// Secrets are local-only (no Universal Clipboard) and expire after the Settings → Security delay.
    /// If the app is in front then, it also clears them unless something was copied since (change count).
    @MainActor
    static func copy(_ text: String, secret: Bool, toast: Bool = true) {
        wipe?.cancel()
        wipe = nil
        let seconds = Session.clipboardSeconds
        if secret {
            UIPasteboard.general.setItems(
                [["public.utf8-plain-text": text]],
                options: [.localOnly: true, .expirationDate: Date().addingTimeInterval(TimeInterval(seconds))]
            )
            let change = UIPasteboard.general.changeCount
            wipe = Task { @MainActor in
                try? await Task.sleep(nanoseconds: UInt64(max(seconds, 1)) * 1_000_000_000)
                guard !Task.isCancelled,
                      UIApplication.shared.applicationState == .active,
                      UIPasteboard.general.changeCount == change else { return }
                UIPasteboard.general.items = []
                Toaster.shared.show(L("clipboard_cleared"))
            }
        } else {
            UIPasteboard.general.string = text
        }
        UINotificationFeedbackGenerator().notificationOccurred(.success)
        if toast { Toaster.shared.show(secret ? L("copied_clears_in", seconds) : L("copied")) }
    }
}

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

// MARK: - Touch watch

/// Reports every touch without joining it. A SwiftUI gesture over the app, even simultaneous, breaks UIKit
/// controls (the search field's clear and close buttons); a window recognizer that fails at once does not.
struct TouchWatch: UIViewRepresentable {
    let action: () -> Void

    func makeUIView(context: Context) -> WatchView { WatchView(action: action) }

    func updateUIView(_ view: WatchView, context: Context) { view.watcher.action = action }

    final class WatchView: UIView {
        let watcher = TouchWatcher()

        init(action: @escaping () -> Void) {
            super.init(frame: .zero)
            watcher.action = action
            isUserInteractionEnabled = false
        }

        required init?(coder: NSCoder) { nil }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            watcher.view?.removeGestureRecognizer(watcher)
            window?.addGestureRecognizer(watcher)
        }
    }

    final class TouchWatcher: UIGestureRecognizer {
        var action: () -> Void = {}

        override init(target: Any?, action: Selector?) {
            super.init(target: target, action: action)
            cancelsTouchesInView = false
            delaysTouchesBegan = false
            delaysTouchesEnded = false
        }

        convenience init() { self.init(target: nil, action: nil) }

        override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
            action()
            state = .failed
        }

        override func canPrevent(_ preventedGestureRecognizer: UIGestureRecognizer) -> Bool { false }
        override func canBePrevented(by preventingGestureRecognizer: UIGestureRecognizer) -> Bool { false }
    }
}
