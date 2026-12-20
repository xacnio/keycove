import SwiftUI
import UIKit
import PhotosUI
import UniformTypeIdentifiers

// The app's own bridges for iOS 15 and 16 (the ones the extensions share are in Shared/Compat.swift): the newer SwiftUI
// when it is there, the nearest older way before.

// MARK: - Launch

/// Before iOS 16 lists can't drop their background and the navigation bar can't be made see-through per screen
/// (`keycoveScreen()`), so it is done once for the whole app.
enum LegacyAppearance {
    static func apply() {
        guard #unavailable(iOS 16.0) else { return }
        UITableView.appearance().backgroundColor = .clear
        UITableViewCell.appearance().backgroundColor = .clear
        let bar = UINavigationBarAppearance()
        bar.configureWithTransparentBackground()
        let text = UIColor(Palette.text)
        bar.titleTextAttributes = [.foregroundColor: text]
        bar.largeTitleTextAttributes = [.foregroundColor: text]
        UINavigationBar.appearance().standardAppearance = bar
        UINavigationBar.appearance().compactAppearance = bar
        UINavigationBar.appearance().scrollEdgeAppearance = bar
    }
}

/// The search fields the system draws for `searchable` (home, the category lists): a pane of the cards' dark glass, a shade
/// with a light edge, instead of the light grey field that turns pale on a bright picture. iOS 26 draws its search field
/// in Liquid Glass, which keeps itself readable, so it is left as it is. Made again when the theme changes (`Look`): the
/// light theme's is milky white.
enum SearchFieldLook {
    static func apply() {
        guard #unavailable(iOS 26.0) else { return }
        let height: CGFloat = 36
        let radius: CGFloat = 11
        let side = radius * 2 + 2
        let renderer = UIGraphicsImageRenderer(size: CGSize(width: side, height: height))
        let image = renderer.image { _ in
            let rect = CGRect(x: 0, y: 0, width: side, height: height)
            let pane = UIBezierPath(roundedRect: rect, cornerRadius: radius)
            (ThemeFlag.light ? UIColor.white.withAlphaComponent(0.6) : UIColor.black.withAlphaComponent(0.40)).setFill()
            pane.fill()
            let edge = UIBezierPath(roundedRect: rect.insetBy(dx: 0.5, dy: 0.5), cornerRadius: radius - 0.5)
            (ThemeFlag.light ? UIColor.black.withAlphaComponent(0.08) : UIColor.white.withAlphaComponent(0.14)).setStroke()
            edge.lineWidth = 1
            edge.stroke()
        }
        .resizableImage(withCapInsets: UIEdgeInsets(top: radius, left: radius, bottom: radius, right: radius))
        UISearchBar.appearance().setSearchFieldBackgroundImage(image, for: .normal)
    }
}

// MARK: - Sheets

/// The heights a sheet can rest at (`PresentationDetent`, iOS 16).
enum SheetHeight: Hashable {
    case medium
    case large
    case fraction(CGFloat)
    /// A fixed height in points (a sheet as tall as its content).
    case height(CGFloat)

    @available(iOS 16.0, *)
    fileprivate var detent: PresentationDetent {
        switch self {
        case .medium: return .medium
        case .large: return .large
        case .fraction(let share): return .fraction(share)
        case .height(let points): return .height(points)
        }
    }
}

private struct SheetLook: ViewModifier {
    let heights: [SheetHeight]
    let indicator: Bool
    let background: Color?

    func body(content: Content) -> some View {
        if #available(iOS 16.0, *) {
            withIndicator(withBackground(content).presentationDetents(Set(heights.map(\.detent))))
        } else {
            withBackground(content)
        }
    }

    @available(iOS 16.0, *)
    @ViewBuilder private func withIndicator<V: View>(_ view: V) -> some View {
        if indicator { view.presentationDragIndicator(.visible) } else { view }
    }

    @ViewBuilder private func withBackground<V: View>(_ view: V) -> some View {
        if let background {
            if #available(iOS 16.4, *) {
                view.presentationBackground(background)
            } else {
                view.background(background.ignoresSafeArea())
            }
        } else {
            view
        }
    }
}

extension View {
    /// A sheet's resting heights, its grabber and its background. Before iOS 16 a sheet is always full height, without the
    /// grabber; the background is laid behind the content until iOS 16.4.
    func sheetLook(_ heights: [SheetHeight], indicator: Bool = false, background: Color? = nil) -> some View {
        modifier(SheetLook(heights: heights, indicator: indicator, background: background))
    }
}

// MARK: - Text and feedback

extension View {
    /// At most `lines` lines, and always as tall as that many (`lineLimit(_:reservesSpace:)`, iOS 16); before, a hidden text
    /// of that many lines holds the room. Put it before `.font`, so the hidden text takes the same font.
    @ViewBuilder
    func reservingLines(_ lines: Int) -> some View {
        if #available(iOS 16.0, *) {
            lineLimit(lines, reservesSpace: true)
        } else {
            ZStack(alignment: .topLeading) {
                Text(Array(repeating: " ", count: lines).joined(separator: "\n"))
                    .hidden()
                    .accessibilityHidden(true)
                lineLimit(lines)
            }
        }
    }

    /// A number that rolls its digits as it changes (iOS 16; before, it just changes).
    @ViewBuilder
    func numericTextTransition() -> some View {
        if #available(iOS 16.0, *) {
            contentTransition(.numericText())
        } else {
            self
        }
    }

    /// A light tick each time `trigger` changes (`sensoryFeedback(.selection)`, iOS 17; the UIKit generator before).
    @ViewBuilder
    func selectionFeedback<T: Equatable>(trigger: T) -> some View {
        if #available(iOS 17.0, *) {
            sensoryFeedback(.selection, trigger: trigger)
        } else {
            onChangeCompat(of: trigger) { _, _ in UISelectionFeedbackGenerator().selectionChanged() }
        }
    }

    /// A keyboard shortcut only when one is given (the optional form is iOS 15.4's).
    @ViewBuilder
    func keyboardShortcut(ifAny shortcut: KeyboardShortcut?) -> some View {
        if #available(iOS 15.4, *) {
            keyboardShortcut(shortcut)
        } else if let shortcut {
            keyboardShortcut(shortcut)
        } else {
            self
        }
    }
}

// MARK: - Flow

/// Children left to right, wrapping onto new lines: what the app's flow `Layout`s do, for iOS 15, which has no `Layout`.
/// The children are measured first and then moved into their rows with alignment guides; the flow takes the whole width
/// it is offered.
struct LegacyFlow<Content: View>: View {
    let spacing: CGFloat
    let lineSpacing: CGFloat
    private let content: Content

    init(spacing: CGFloat, lineSpacing: CGFloat, @ViewBuilder content: () -> Content) {
        self.spacing = spacing
        self.lineSpacing = lineSpacing
        self.content = content()
    }

    var body: some View {
        _VariadicView.Tree(FlowRoot(spacing: spacing, lineSpacing: lineSpacing)) { content }
    }
}

private struct FlowRoot: _VariadicView_MultiViewRoot {
    let spacing: CGFloat
    let lineSpacing: CGFloat

    func body(children: _VariadicView.Children) -> some View {
        FlowRows(children: children, spacing: spacing, lineSpacing: lineSpacing)
    }
}

private struct FlowRows: View {
    let children: _VariadicView.Children
    let spacing: CGFloat
    let lineSpacing: CGFloat
    @State private var sizes: [AnyHashable: CGSize] = [:]
    @State private var width: CGFloat = 0

    var body: some View {
        let origins = arrange()
        ZStack(alignment: .topLeading) {
            ForEach(children) { child in
                child
                    .fixedSize()
                    .background(GeometryReader { proxy in
                        Color.clear.preference(key: FlowSizes.self, value: [child.id: proxy.size])
                    })
                    .alignmentGuide(.leading) { _ in -(origins[child.id]?.x ?? 0) }
                    .alignmentGuide(.top) { _ in -(origins[child.id]?.y ?? 0) }
            }
        }
        .frame(maxWidth: .infinity, alignment: .topLeading)
        .background(GeometryReader { proxy in
            Color.clear.preference(key: FlowWidth.self, value: proxy.size.width)
        })
        .onPreferenceChange(FlowSizes.self) { sizes = $0 }
        .onPreferenceChange(FlowWidth.self) { width = $0 }
    }

    /// Where each child goes, row by row in the width measured (all on one row until it is known).
    private func arrange() -> [AnyHashable: CGPoint] {
        let limit = width > 0 ? width : .infinity
        var origins: [AnyHashable: CGPoint] = [:]
        var x: CGFloat = 0
        var y: CGFloat = 0
        var rowHeight: CGFloat = 0
        for child in children {
            let size = sizes[child.id] ?? .zero
            if x > 0, x + size.width > limit {
                x = 0
                y += rowHeight + lineSpacing
                rowHeight = 0
            }
            origins[child.id] = CGPoint(x: x, y: y)
            x += size.width + spacing
            rowHeight = max(rowHeight, size.height)
        }
        return origins
    }
}

private struct FlowSizes: PreferenceKey {
    static var defaultValue: [AnyHashable: CGSize] = [:]
    static func reduce(value: inout [AnyHashable: CGSize], nextValue: () -> [AnyHashable: CGSize]) {
        value.merge(nextValue()) { $1 }
    }
}

private struct FlowWidth: PreferenceKey {
    static var defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) {
        value = max(value, nextValue())
    }
}

// MARK: - Sharing and photos

/// Shares a text (`ShareLink`, iOS 16); before, a button that brings up the system's share sheet.
struct ShareButton<Label: View>: View {
    let item: String
    private let label: Label
    @State private var sharing = false

    init(item: String, @ViewBuilder label: () -> Label) {
        self.item = item
        self.label = label()
    }

    var body: some View {
        if #available(iOS 16.0, *) {
            ShareLink(item: item) { label }
        } else {
            Button { sharing = true } label: { label }
                .sheet(isPresented: $sharing) {
                    ActivitySheet(items: [item]) { sharing = false }.ignoresSafeArea()
                }
        }
    }
}

private struct ActivitySheet: UIViewControllerRepresentable {
    let items: [Any]
    /// The person shared or cancelled.
    let done: () -> Void

    func makeUIViewController(context: Context) -> UIActivityViewController {
        let controller = UIActivityViewController(activityItems: items, applicationActivities: nil)
        controller.completionWithItemsHandler = { _, _, _, _ in done() }
        return controller
    }

    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}

/// A picture the person chose, read when it is needed: nil when it can't be read.
struct PickedPhoto {
    let data: () async -> Data?
}

/// Lets the person choose one picture from the library (`PhotosPicker`, iOS 16); before, a button that brings up the
/// system's photo picker (`PHPickerViewController`). Neither needs access to the whole library.
struct PhotoPickerButton<Label: View>: View {
    let onPick: (PickedPhoto) -> Void
    private let label: Label
    @State private var picking = false

    init(onPick: @escaping (PickedPhoto) -> Void, @ViewBuilder label: () -> Label) {
        self.onPick = onPick
        self.label = label()
    }

    var body: some View {
        if #available(iOS 16.0, *) {
            ModernPhotoPicker(onPick: onPick, label: label)
        } else {
            Button { picking = true } label: { label }
                .sheet(isPresented: $picking) {
                    LegacyPhotoPicker { provider in
                        picking = false
                        guard let provider else { return }
                        onPick(PickedPhoto { await Self.load(provider) })
                    }
                    .ignoresSafeArea()
                }
        }
    }

    private static func load(_ provider: NSItemProvider) async -> Data? {
        await withCheckedContinuation { continuation in
            provider.loadDataRepresentation(forTypeIdentifier: UTType.image.identifier) { data, _ in
                continuation.resume(returning: data)
            }
        }
    }
}

@available(iOS 16.0, *)
private struct ModernPhotoPicker<Label: View>: View {
    let onPick: (PickedPhoto) -> Void
    let label: Label
    @State private var item: PhotosPickerItem?

    var body: some View {
        PhotosPicker(selection: $item, matching: .images) { label }
            .onChangeCompat(of: item) { _, chosen in
                guard let chosen else { return }
                item = nil
                onPick(PickedPhoto { try? await chosen.loadTransferable(type: Data.self) })
            }
    }
}

/// The system's photo picker for one picture; `done` gets it, or nil when the person cancelled.
private struct LegacyPhotoPicker: UIViewControllerRepresentable {
    let done: (NSItemProvider?) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(done: done) }

    func makeUIViewController(context: Context) -> PHPickerViewController {
        var configuration = PHPickerConfiguration()
        configuration.filter = .images
        configuration.selectionLimit = 1
        let picker = PHPickerViewController(configuration: configuration)
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_ controller: PHPickerViewController, context: Context) {}

    final class Coordinator: NSObject, PHPickerViewControllerDelegate {
        let done: (NSItemProvider?) -> Void

        init(done: @escaping (NSItemProvider?) -> Void) {
            self.done = done
        }

        func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
            done(results.first?.itemProvider)
        }
    }
}
