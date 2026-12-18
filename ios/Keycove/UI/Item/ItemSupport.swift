import SwiftUI
import UIKit
import CoreImage
import CoreImage.CIFilterBuiltins
import UniformTypeIdentifiers

// Small pieces the item screens share.

// MARK: - Flow layout

/// Chips that wrap onto the next line (Compose's `FlowRow`).
struct ItemFlow<Content: View>: View {
    var spacing: CGFloat = 8
    var lineSpacing: CGFloat = 8
    private let content: Content

    init(spacing: CGFloat = 8, lineSpacing: CGFloat = 8, @ViewBuilder content: () -> Content) {
        self.spacing = spacing
        self.lineSpacing = lineSpacing
        self.content = content()
    }

    var body: some View {
        if #available(iOS 16.0, *) {
            ItemFlowLayout(spacing: spacing, lineSpacing: lineSpacing) { content }
        } else {
            LegacyFlow(spacing: spacing, lineSpacing: lineSpacing) { content }
        }
    }
}

@available(iOS 16.0, *)
private struct ItemFlowLayout: Layout {
    var spacing: CGFloat = 8
    var lineSpacing: CGFloat = 8

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        let rows = arrange(width: width, subviews: subviews)
        let height = rows.last.map { $0.y + $0.height } ?? 0
        let used = rows.map { $0.width }.max() ?? 0
        return CGSize(width: proposal.width ?? used, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let rows = arrange(width: bounds.width, subviews: subviews)
        for row in rows {
            var x = bounds.minX
            for index in row.indices {
                let size = subviews[index].sizeThatFits(.unspecified)
                subviews[index].place(at: CGPoint(x: x, y: bounds.minY + row.y), proposal: ProposedViewSize(size))
                x += size.width + spacing
            }
        }
    }

    private struct Row {
        var indices: [Int] = []
        var y: CGFloat = 0
        var width: CGFloat = 0
        var height: CGFloat = 0
    }

    private func arrange(width: CGFloat, subviews: Subviews) -> [Row] {
        var rows: [Row] = []
        var current = Row()
        for index in subviews.indices {
            let size = subviews[index].sizeThatFits(.unspecified)
            let needed = current.indices.isEmpty ? size.width : current.width + spacing + size.width
            if needed > width, !current.indices.isEmpty {
                rows.append(current)
                current = Row(y: current.y + current.height + lineSpacing)
            }
            current.width = current.indices.isEmpty ? size.width : current.width + spacing + size.width
            current.height = max(current.height, size.height)
            current.indices.append(index)
        }
        if !current.indices.isEmpty { rows.append(current) }
        return rows
    }
}

// MARK: - Saving to a file

/// Bytes handed to `fileExporter`: a key, a certificate chain, an attached file.
struct ItemExportDocument: FileDocument {
    static var readableContentTypes: [UTType] { [.data] }
    var data: Data

    init(data: Data) { self.data = data }

    init(configuration: ReadConfiguration) throws {
        data = configuration.file.regularFileContents ?? Data()
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: data)
    }
}

/// A file waiting for the person to choose where it goes.
struct ItemExportRequest: Identifiable {
    let id = UUID()
    let name: String
    let data: Data
}

// MARK: - QR code

/// `text` as a QR code, dark on white so any camera reads it.
struct ItemQrCode: View {
    let text: String

    var body: some View {
        if let image = ItemQrCode.make(text) {
            Image(uiImage: image)
                .interpolation(.none)
                .resizable()
                .scaledToFit()
                .padding(8)
                .background(Color.white)
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        } else {
            Text(L("itm_qr_failed")).font(.kcCallout).foregroundStyle(Palette.warn)
        }
    }

    static func make(_ text: String) -> UIImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(text.utf8)
        filter.correctionLevel = "M"
        guard let output = filter.outputImage else { return nil }
        let scaled = output.transformed(by: CGAffineTransform(scaleX: 10, y: 10))
        guard let cg = CIContext().createCGImage(scaled, from: scaled.extent) else { return nil }
        return UIImage(cgImage: cg)
    }
}

// MARK: - Small controls

/// A switch with a label and a note under it.
struct ItemSwitchRow: View {
    let label: String
    var subtitle: String?
    @Binding var isOn: Bool
    @Environment(\.look) private var look

    var body: some View {
        Toggle(isOn: $isOn) {
            VStack(alignment: .leading, spacing: 2) {
                Text(label).font(.kcBody).foregroundStyle(Palette.text)
                if let subtitle {
                    Text(subtitle).font(.kcCaption).foregroundStyle(Palette.mute)
                }
            }
        }
        .tint(look.accent)
        .frame(minHeight: 44)
    }
}

/// A text button with an icon, for the small actions under a field.
struct ItemSmallAction: View {
    let text: String
    let symbol: String
    let action: () -> Void
    @Environment(\.look) private var look

    var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                Image(systemName: symbol).font(.system(size: 15, weight: .medium))
                Text(text).font(.kcButton)
            }
            .foregroundStyle(look.accentText)
            .padding(.horizontal, 10).padding(.vertical, 8)
            .frame(minHeight: 40)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

/// A short explanation under a control.
struct ItemHint: View {
    let text: String
    var color: Color = Palette.mute

    var body: some View {
        Text(text).font(.kcCaption).foregroundStyle(color)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 4)
    }
}

/// A round icon button, as on the toolbars and rows.
struct ItemIconButton: View {
    let symbol: String
    var color: Color = Palette.dim
    var label: String = ""
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 17))
                .foregroundStyle(color)
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}

/// 512 B, 12,3 KB, 4,1 MB.
func fileSizeText(_ bytes: Int64) -> String {
    func one(_ value: Double) -> String { String(format: "%.1f", value).replacingOccurrences(of: ".", with: ",") }
    if bytes < 1024 { return "\(bytes) B" }
    if bytes < 1024 * 1024 { return "\(one(Double(bytes) / 1024)) KB" }
    return "\(one(Double(bytes) / (1024 * 1024))) MB"
}
