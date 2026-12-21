// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import UIKit

// The apps support iOS 15. Newer SwiftUI APIs are used when available, the nearest older one before.

// MARK: - Changes

private struct ChangeOf<Value: Equatable>: ViewModifier {
    let value: Value
    let action: (Value, Value) -> Void

    func body(content: Content) -> some View {
        if #available(iOS 17.0, *) {
            content.onChange(of: value) { old, new in action(old, new) }
        } else {
            // The capture list keeps the pre-change value.
            content.onChange(of: value) { [value] new in action(value, new) }
        }
    }
}

extension View {
    /// Two-value onChange on every iOS (that form is iOS 17+).
    func onChangeCompat<Value: Equatable>(of value: Value, _ action: @escaping (_ old: Value, _ new: Value) -> Void) -> some View {
        modifier(ChangeOf(value: value, action: action))
    }
}

// MARK: - Navigation

/// NavigationStack, or NavigationView as a stack before iOS 16 (iPad too).
struct StackNavigation<Content: View>: View {
    private let content: Content

    init(@ViewBuilder content: () -> Content) {
        self.content = content()
    }

    var body: some View {
        if #available(iOS 16.0, *) {
            NavigationStack { content }
        } else {
            NavigationView { content }.navigationViewStyle(.stack)
        }
    }
}

/// Before iOS 16: NavigationView with one hidden link per level, active while the path reaches it;
/// the system back trims the path.
struct PathNavigation<Value: Hashable, Root: View, Destination: View>: View {
    @Binding var path: [Value]
    private let root: Root
    private let destination: (Value) -> Destination

    init(path: Binding<[Value]>, @ViewBuilder root: () -> Root, @ViewBuilder destination: @escaping (Value) -> Destination) {
        _path = path
        self.root = root()
        self.destination = destination
    }

    var body: some View {
        if #available(iOS 16.0, *) {
            NavigationStack(path: $path) {
                root.navigationDestination(for: Value.self, destination: destination)
            }
        } else {
            NavigationView {
                root.background(PathLink(path: $path, level: 0, destination: destination))
            }
            .navigationViewStyle(.stack)
        }
    }
}

/// One level's hidden link before iOS 16; the next level's sits behind its screen.
private struct PathLink<Value: Hashable, Destination: View>: View {
    @Binding var path: [Value]
    let level: Int
    let destination: (Value) -> Destination
    /// Kept while it slides away after the path shrinks.
    @State private var last: Value?
    /// NavigationView drops a link activated while its screen is still pushing: a path that grew
    /// by two at once slid straight back. Deeper levels wait for their screen to settle.
    @State private var settled = false

    private var current: Value? { level < path.count ? path[level] : nil }

    var body: some View {
        NavigationLink(isActive: active) {
            if let value = current ?? last {
                destination(value)
                    .id(value)
                    .background(PathLink(path: $path, level: level + 1, destination: destination))
            }
        } label: {
            EmptyView()
        }
        .hidden()
        .onAppear {
            if let current { last = current }
            // The root's link has no push to wait for.
            if level == 0 {
                settled = true
            } else if !settled {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.55) { settled = true }
            }
        }
        .onChangeCompat(of: current) { _, new in if let new { last = new } }
    }

    private var active: Binding<Bool> {
        Binding(
            get: { level < path.count && settled },
            set: { on in if !on, level < path.count { path.removeSubrange(level...) } }
        )
    }
}

// MARK: - Toolbar

extension View {
    /// Toolbars take `if` only from iOS 16; before, the item stays and its view comes and goes.
    @ViewBuilder
    func toolbarItem<Content: View>(
        _ placement: ToolbarItemPlacement,
        if condition: Bool,
        @ViewBuilder content: () -> Content
    ) -> some View {
        let views = content()
        if #available(iOS 16.0, *) {
            toolbar { if condition { ToolbarItem(placement: placement) { views } } }
        } else {
            toolbar { ToolbarItem(placement: placement) { if condition { views } } }
        }
    }

    /// `toolbarItem(_:if:content:)` for a group of items.
    @ViewBuilder
    func toolbarItemGroup<Content: View>(
        _ placement: ToolbarItemPlacement,
        if condition: Bool,
        @ViewBuilder content: () -> Content
    ) -> some View {
        let views = content()
        if #available(iOS 16.0, *) {
            toolbar { if condition { ToolbarItemGroup(placement: placement) { views } } }
        } else {
            toolbar { ToolbarItemGroup(placement: placement) { if condition { views } } }
        }
    }

    @ViewBuilder
    func hidesNavigationBar() -> some View {
        if #available(iOS 16.0, *) {
            toolbar(.hidden, for: .navigationBar)
        } else {
            navigationBarHidden(true)
        }
    }
}

// MARK: - Scrolling

extension View {
    /// Interactive keyboard dismissal (iOS 16+; before, the keyboard stays).
    @ViewBuilder
    func dismissesKeyboardOnScroll() -> some View {
        if #available(iOS 16.0, *) {
            scrollDismissesKeyboard(.interactively)
        } else {
            self
        }
    }

    /// Clears list/form backgrounds. Before iOS 16 LegacyAppearance clears table views at launch.
    @ViewBuilder
    func hidesScrollBackground() -> some View {
        if #available(iOS 16.0, *) {
            scrollContentBackground(.hidden)
        } else {
            self
        }
    }

    /// Bounces only when content overflows (iOS 16.4+; before, always).
    @ViewBuilder
    func bouncesOnlyWhenScrollable() -> some View {
        if #available(iOS 16.4, *) {
            scrollBounceBehavior(.basedOnSize)
        } else {
            self
        }
    }
}

// MARK: - Text

/// TextField(axis: .vertical). Before iOS 16: a TextEditor sized by a hidden copy of the text,
/// with the prompt overlaid while empty.
struct GrowingTextField: View {
    @Binding var text: String
    var prompt: Text?
    let lines: ClosedRange<Int>
    /// Before iOS 16: the hidden copy's height.
    @State private var height: CGFloat = 0

    init(text: Binding<String>, prompt: Text? = nil, lines: ClosedRange<Int>) {
        _text = text
        self.prompt = prompt
        self.lines = lines
        if #unavailable(iOS 16.0) {
            // TextEditor is a UITextView; without this it paints its own background.
            UITextView.appearance().backgroundColor = .clear
        }
    }

    var body: some View {
        if #available(iOS 16.0, *) {
            TextField("", text: $text, prompt: prompt, axis: .vertical).lineLimit(lines)
        } else {
            ZStack(alignment: .topLeading) {
                Text(measured)
                    .lineLimit(lines.upperBound)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(GeometryReader { proxy in
                        Color.clear.preference(key: GrowingHeight.self, value: proxy.size.height)
                    })
                    .opacity(0)
                    .accessibilityHidden(true)
                TextEditor(text: $text)
                    // Undo the text view's insets so the text aligns with other fields.
                    .padding(.horizontal, -5)
                    .padding(.vertical, -8)
                    .frame(height: height)
                if text.isEmpty, let prompt {
                    prompt.allowsHitTesting(false)
                }
            }
            .onPreferenceChange(GrowingHeight.self) { height = $0 }
        }
    }

    /// Padded with empty lines up to `lines.lowerBound`.
    private var measured: String {
        let count = text.split(separator: "\n", omittingEmptySubsequences: false).count
        // A trailing empty line takes room in the editor; a space makes it take room here too.
        let shown = text.hasSuffix("\n") ? text + " " : text
        return shown + String(repeating: "\n ", count: max(lines.lowerBound - count, 0))
    }
}

private struct GrowingHeight: PreferenceKey {
    static var defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) {
        value = max(value, nextValue())
    }
}
