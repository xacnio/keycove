import SwiftUI
import UIKit

// The app and its extensions run from iOS 15. Where SwiftUI only has the newer way, these use it when it is there and the
// nearest older one before, so iOS 16 and later behave as they always did.

// MARK: - Changes

private struct ChangeOf<Value: Equatable>: ViewModifier {
    let value: Value
    let action: (Value, Value) -> Void

    func body(content: Content) -> some View {
        if #available(iOS 17.0, *) {
            content.onChange(of: value) { old, new in action(old, new) }
        } else {
            // The capture list keeps the value this body was made with: the one before the change.
            content.onChange(of: value) { [value] new in action(value, new) }
        }
    }
}

extension View {
    /// `onChange(of:)` with the old and the new value on every iOS (the two-value form is iOS 17's).
    func onChangeCompat<Value: Equatable>(of value: Value, _ action: @escaping (_ old: Value, _ new: Value) -> Void) -> some View {
        modifier(ChangeOf(value: value, action: action))
    }
}

// MARK: - Navigation

/// A navigation stack without a path: `NavigationStack`, or before iOS 16 `NavigationView` as a stack (on the iPad too).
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

/// A navigation stack driven by `path`: `NavigationStack(path:)` with `navigationDestination(for:)`. Before iOS 16 a
/// `NavigationView` with one hidden link per level, each active while the path reaches that deep; the system's back (button
/// or swipe) cuts the path to the level it went back to.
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

/// The hidden link of one level of `PathNavigation` before iOS 16; the next level's link sits behind its screen.
private struct PathLink<Value: Hashable, Destination: View>: View {
    @Binding var path: [Value]
    let level: Int
    let destination: (Value) -> Destination
    /// The screen this level last showed, kept while it slides away after the path got shorter.
    @State private var last: Value?
    /// Whether the screen this link sits behind has finished sliding in. `NavigationView` drops a link turned on while
    /// its screen is still being pushed: a path that grew by two at once (a login opened inside its site's grid) showed
    /// the second screen and slid straight back to the first. A deeper level waits for its screen to settle.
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
            // The root's link has no push to wait for; a deeper one waits out the push of the screen it sits behind.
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
    /// A toolbar item shown only while `condition` holds. A toolbar takes an `if` from iOS 16; before, the item stays and
    /// its view comes and goes.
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

    /// No navigation bar on this screen.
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
    /// Dragging the content down takes the keyboard away with it (iOS 16; before, the keyboard stays).
    @ViewBuilder
    func dismissesKeyboardOnScroll() -> some View {
        if #available(iOS 16.0, *) {
            scrollDismissesKeyboard(.interactively)
        } else {
            self
        }
    }

    /// Lists and forms without their own background, so what is behind shows. Before iOS 16 the app clears the table
    /// views once at launch instead (`LegacyAppearance`).
    @ViewBuilder
    func hidesScrollBackground() -> some View {
        if #available(iOS 16.0, *) {
            scrollContentBackground(.hidden)
        } else {
            self
        }
    }

    /// Bounces only when the content is taller than the screen (iOS 16.4; before, it always bounces).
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

/// A text field that grows from `lines.lowerBound` to `lines.upperBound` lines as the text gets longer, then scrolls
/// (`TextField(axis: .vertical)`). Before iOS 16 a `TextEditor` as tall as a hidden copy of its text, with the prompt laid
/// over it while it is empty.
struct GrowingTextField: View {
    @Binding var text: String
    var prompt: Text?
    let lines: ClosedRange<Int>
    /// Before iOS 16: the height of the hidden copy, which the editor takes.
    @State private var height: CGFloat = 0

    init(text: Binding<String>, prompt: Text? = nil, lines: ClosedRange<Int>) {
        _text = text
        self.prompt = prompt
        self.lines = lines
        if #unavailable(iOS 16.0) {
            // The editor is a UITextView; without this it paints its own background over the field's.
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
                    // The text view's own insets, taken back so the text lines up with the other fields.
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

    /// The text, with empty lines added up to `lines.lowerBound`.
    private var measured: String {
        let count = text.split(separator: "\n", omittingEmptySubsequences: false).count
        // A last empty line still takes room in the editor, so it gets a space to take room here too.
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
