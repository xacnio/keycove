// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import UIKit
import PhotosUI
import UniformTypeIdentifiers

// iOS 15/16 bridges for the app (extension ones are in Shared/Compat.swift).

// MARK: - Launch

/// Before iOS 16 lists can't drop their background nor bars go clear per screen, so it's set app-wide.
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

/// Dark glass for system search fields; the default grey turns pale on bright pictures.
/// iOS 26's Liquid Glass field is left alone. Rebuilt on theme change (light theme: milky white).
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

enum SheetHeight: Hashable {
    case medium
    case large
    case fraction(CGFloat)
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
    /// Before iOS 16 sheets are always full height without a grabber;
    /// the background goes behind the content until iOS 16.4.
    func sheetLook(_ heights: [SheetHeight], indicator: Bool = false, background: Color? = nil) -> some View {
        modifier(SheetLook(heights: heights, indicator: indicator, background: background))
    }
}

// MARK: - Text and feedback

extension View {
    /// Reserves room for `lines` (iOS 16 `lineLimit(_:reservesSpace:)`; a hidden text before).
    /// Put it before `.font` so the hidden text matches.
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

    /// Rolls digits on change (iOS 16+).
    @ViewBuilder
    func numericTextTransition() -> some View {
        if #available(iOS 16.0, *) {
            contentTransition(.numericText())
        } else {
            self
        }
    }

    /// Selection haptic on change (`sensoryFeedback` iOS 17; UIKit generator before).
    @ViewBuilder
    func selectionFeedback<T: Equatable>(trigger: T) -> some View {
        if #available(iOS 17.0, *) {
            sensoryFeedback(.selection, trigger: trigger)
        } else {
            onChangeCompat(of: trigger) { _, _ in UISelectionFeedbackGenerator().selectionChanged() }
        }
    }

    /// The optional form needs iOS 15.4.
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

/// Wrapping row for iOS 15 (no `Layout`): measures children, then places them with alignment guides.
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

    /// All on one row until the width is known.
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

/// `ShareLink` on iOS 16+; the system share sheet before.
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
    let done: () -> Void

    func makeUIViewController(context: Context) -> UIActivityViewController {
        let controller = UIActivityViewController(activityItems: items, applicationActivities: nil)
        controller.completionWithItemsHandler = { _, _, _, _ in done() }
        return controller
    }

    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}

struct PickedPhoto {
    let data: () async -> Data?
}

/// `PhotosPicker` on iOS 16+, `PHPickerViewController` before. Neither needs full library access.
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
