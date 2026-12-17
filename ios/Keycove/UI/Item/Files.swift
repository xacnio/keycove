import SwiftUI
import PDFKit
import ImageIO
import UniformTypeIdentifiers
import KeycoveCore

// Files in the vault: "new file" items, files attached to an item, and showing one inside the item
// (Android's `Files.kt` and `FilePreview.kt`).

// MARK: - Picking and importing

/// What came of importing a few picked files.
struct FileImportOutcome {
    var added = 0
    /// The id the last one was saved as.
    var last: String?
    /// "name: reason" of the last one that failed.
    var failed: String?
}

private struct FileImportFailure: LocalizedError {
    let text: String
    var errorDescription: String? { text }
}

/// Reads each picked file and hands it to `add` (which returns what it was saved as), one after the other.
@MainActor
func importPickedFiles(_ urls: [URL], session: Session, add: @escaping (String, Data) throws -> String) async -> FileImportOutcome {
    var outcome = FileImportOutcome()
    let limit = Int64(KeycoveCore.maxFileSize())
    for url in urls {
        let name = url.lastPathComponent.isEmpty ? "file" : url.lastPathComponent
        let opened = url.startAccessingSecurityScopedResource()
        defer { if opened { url.stopAccessingSecurityScopedResource() } }
        do {
            let saved = try await session.work { () -> String in
                if let size = try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize, Int64(size) > limit {
                    throw FileImportFailure(text: L("itm_attachment_too_large"))
                }
                guard let bytes = try? Data(contentsOf: url) else {
                    throw FileImportFailure(text: L("itm_file_unreadable"))
                }
                return try add(name, bytes)
            }
            outcome.added += 1
            outcome.last = saved
        } catch {
            outcome.failed = "\(name): \(describe(error))"
        }
    }
    return outcome
}

/// "New file": the system's picker opens at once; each picked file becomes a file item, and the last one made opens.
struct NewFilesScreen: View {
    @EnvironmentObject private var session: Session
    @EnvironmentObject private var router: Router
    @Environment(\.look) private var look
    @State private var importing = false
    @State private var started = false
    @State private var answered = false
    @State private var working = false

    var body: some View {
        ZStack {
            Color.clear
            if working { ProgressView().tint(look.accent) }
        }
        .keycoveScreen()
        .navigationBarTitleDisplayMode(.inline)
        .task {
            guard !started else { return }
            started = true
            // The screen has to be on show before the picker can come up over it.
            try? await Task.sleep(nanoseconds: 350_000_000)
            importing = true
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            answered = true
            switch result {
            case .success(let urls) where !urls.isEmpty:
                Task { await add(urls) }
            default:
                router.pop()
            }
        }
        .onChange(of: importing) { _, open in
            guard !open else { return }
            // Closing the picker without choosing gives no answer; wait a moment for one before leaving.
            Task {
                try? await Task.sleep(nanoseconds: 700_000_000)
                if !answered { router.pop() }
            }
        }
    }

    private func add(_ urls: [URL]) async {
        working = true
        let outcome = await importPickedFiles(urls, session: session) { name, bytes in
            try KeycoveCore.addFileItem(name: name, bytes: bytes)
        }
        session.reload()
        if let failed = outcome.failed {
            Toaster.shared.show(failed)
        } else if outcome.added > 1 {
            Toaster.shared.show(Lp("itm_files_added", outcome.added))
        }
        working = false
        if let last = outcome.last { router.replaceTop(with: .detail(last)) } else { router.pop() }
    }
}

// MARK: - The files of an item

/// Adding, saving and removing an item's files.
struct FileActions {
    let add: () -> Void
    let save: (FileInfo) -> Void
    let remove: (FileInfo) -> Void
}

/// Whether a file of this name may be shown here; videos and audio aren't.
private func canShow(_ name: String) -> Bool {
    !["mp4", "mov", "mkv", "avi", "webm", "m4v", "mp3", "wav", "m4a", "ogg", "flac"]
        .contains((name as NSString).pathExtension.lowercased())
}

private func isImageName(_ name: String) -> Bool {
    ["png", "jpg", "jpeg", "gif", "webp", "bmp", "heic", "tif", "tiff"].contains((name as NSString).pathExtension.lowercased())
}

/// The item's files, each to save or remove, and a row that adds more.
struct FilesPanel: View {
    let files: [FileInfo]
    let trashed: Bool
    let actions: FileActions
    var itemId: String?
    /// The id of a file item: its file shows at once.
    var previewOf: String?

    @State private var removing: FileInfo?
    @State private var showing: String?
    @Environment(\.look) private var look

    init(files: [FileInfo], trashed: Bool, actions: FileActions, itemId: String? = nil, previewOf: String? = nil) {
        self.files = files
        self.trashed = trashed
        self.actions = actions
        self.itemId = itemId
        self.previewOf = previewOf
        _showing = State(initialValue: previewOf != nil ? files.first?.id : nil)
    }

    var body: some View {
        Panel {
            if let shown = files.first(where: { $0.id == showing }), let itemId {
                FilePreview(itemId: itemId, file: shown)
                RowDivider()
            }
            ForEach(Array(files.enumerated()), id: \.element.id) { index, file in
                if index > 0 { RowDivider() }
                FileRow(
                    file: file, trashed: trashed, shown: showing == file.id,
                    canView: itemId != nil && canShow(file.name),
                    onView: { showing = showing == file.id ? nil : file.id },
                    onSave: { actions.save(file) },
                    onRemove: { removing = file }
                )
            }
            if !trashed {
                RowDivider()
                Button(action: actions.add) {
                    HStack(spacing: 10) {
                        Image(systemName: "plus").font(.system(size: 16, weight: .semibold))
                        Text(L("itm_add_file")).font(.kcBody)
                        Spacer(minLength: 0)
                    }
                    .foregroundStyle(look.accentText)
                    .padding(.horizontal, 16)
                    .frame(minHeight: 52)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
        .onChange(of: files.first?.id) { _, first in
            showing = previewOf != nil ? first : (files.contains { $0.id == showing } ? showing : nil)
        }
        .alert(
            L("itm_remove_file_q"),
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            presenting: removing
        ) { file in
            Button(L("itm_remove_file"), role: .destructive) { actions.remove(file) }
            Button(L("cancel"), role: .cancel) {}
        } message: { file in
            Text(L("itm_remove_file_text", file.name))
        }
    }
}

private struct FileRow: View {
    let file: FileInfo
    let trashed: Bool
    let shown: Bool
    let canView: Bool
    let onView: () -> Void
    let onSave: () -> Void
    let onRemove: () -> Void
    @Environment(\.look) private var look

    var body: some View {
        HStack(spacing: 4) {
            Button(action: canView ? onView : onSave) {
                HStack(spacing: 12) {
                    Image(systemName: isImageName(file.name) ? "photo" : "doc")
                        .font(.system(size: 17))
                        .foregroundStyle(Palette.dim)
                        .frame(width: 36, height: 36)
                        .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(Palette.line))
                    VStack(alignment: .leading, spacing: 2) {
                        Text(file.name).font(.kcBody).foregroundStyle(Palette.text).lineLimit(1).truncationMode(.middle)
                        Text(file.addedAt > 0 ? "\(fileSizeText(Int64(file.size))) · \(relativeTime(file.addedAt))" : fileSizeText(Int64(file.size)))
                            .font(.kcLabel).foregroundStyle(Palette.mute)
                    }
                    Spacer(minLength: 4)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            if canView {
                ItemIconButton(symbol: shown ? "eye.slash" : "eye", label: L(shown ? "itm_hide_file" : "itm_view_file"), action: onView)
            }
            ItemIconButton(symbol: "arrow.down.to.line", color: look.accentText, label: L("itm_save_file"), action: onSave)
            if !trashed {
                ItemIconButton(symbol: "trash", label: L("itm_remove_file"), action: onRemove)
            }
        }
        .padding(.leading, 16).padding(.trailing, 4).padding(.vertical, 8)
        .frame(minHeight: 60)
    }
}

// MARK: - Showing a file

/// Text beyond this is cut, so a large log stays quick to show.
private let maxPreviewText = 256 * 1024

/// What a file shows as, once read.
private enum Shown {
    case loading
    case picture(UIImage)
    case text(String, cut: Bool)
    case pdf(PDFDocument)
    case unsupported(String)
}

/// A file's contents inside the item: a picture, text that can be selected and copied, or a PDF's pages.
/// Read from the vault into memory only; nothing is written out.
struct FilePreview: View {
    let itemId: String
    let file: FileInfo

    @EnvironmentObject private var session: Session
    @State private var shown: Shown = .loading

    var body: some View {
        Group {
            switch shown {
            case .loading:
                note(L("itm_preview_opening"))
            case .picture(let image):
                Image(uiImage: image)
                    .resizable().scaledToFit()
                    .frame(maxWidth: .infinity, maxHeight: 420)
                    .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                    .padding(12)
                    .accessibilityLabel(file.name)
            case .text(let text, let cut):
                VStack(alignment: .leading, spacing: 8) {
                    ScrollView(.horizontal, showsIndicators: false) {
                        Text(text)
                            .font(.system(size: 12.5, design: .monospaced))
                            .foregroundStyle(Palette.text)
                            .lineSpacing(4)
                            .textSelection(.enabled)
                            .padding(.horizontal, 12).padding(.vertical, 10)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Palette.line.opacity(0.35)))
                    if cut {
                        Text(L("itm_text_cut")).font(.kcLabel).foregroundStyle(Palette.mute)
                    }
                }
                .padding(12)
            case .pdf(let document):
                PdfPages(document: document)
            case .unsupported(let reason):
                note(reason)
            }
        }
        .task(id: file.id) {
            shown = .loading
            let id = itemId, fileId = file.id, name = file.name
            do {
                shown = try await session.work { () -> Shown in
                    let bytes = try KeycoveCore.readFile(itemId: id, fileId: fileId)
                    return openFile(name: name, bytes: bytes)
                }
            } catch {
                shown = .unsupported(L("itm_file_unreadable"))
            }
        }
    }

    private func note(_ text: String) -> some View {
        Text(text).font(.kcCallout).foregroundStyle(Palette.dim)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(16)
    }
}

/// Reads a file into what it shows as; runs off the main thread.
private func openFile(name: String, bytes: Data) -> Shown {
    let ext = (name as NSString).pathExtension.lowercased()
    if ["mp4", "mov", "mkv", "avi", "webm", "m4v", "mp3", "wav", "m4a", "ogg", "flac"].contains(ext) {
        return .unsupported(L("itm_preview_media"))
    }
    if ext == "pdf" || bytes.starts(with: Array("%PDF".utf8)) {
        if let document = PDFDocument(data: bytes) { return .pdf(document) }
        return .unsupported(L("itm_pdf_unreadable"))
    }
    if ["png", "jpg", "jpeg", "gif", "webp", "bmp", "heic", "tif", "tiff"].contains(ext) || isPictureBytes(bytes) {
        if let image = decodePicture(bytes) { return .picture(image) }
        return .unsupported(L("itm_preview_unsupported"))
    }
    if isText(bytes) {
        let cut = bytes.count > maxPreviewText
        let slice = bytes.prefix(maxPreviewText)
        // A character cut in half at the end is dropped, not shown as a hole.
        var text = String(decoding: slice, as: UTF8.self)
        if cut, text.hasSuffix("\u{FFFD}") { text.removeLast() }
        return .text(text, cut: cut)
    }
    return .unsupported(L("itm_preview_unsupported"))
}

private func isPictureBytes(_ bytes: Data) -> Bool {
    bytes.starts(with: [0x89, 0x50, 0x4E, 0x47]) || bytes.starts(with: [0xFF, 0xD8, 0xFF])
}

/// Valid UTF-8 without control bytes other than line breaks, tabs and form feeds.
private func isText(_ bytes: Data) -> Bool {
    if bytes.isEmpty { return false }
    let sample = Array(bytes.prefix(64 * 1024))
    if sample.contains(where: { $0 < 32 && ![9, 10, 12, 13].contains($0) }) { return false }
    if String(validatingUTF8: sample.map { CChar(bitPattern: $0) } + [0]) != nil { return true }
    // A character cut at the end of the sample.
    if bytes.count > sample.count, sample.count > 3 {
        return String(validatingUTF8: sample.dropLast(3).map { CChar(bitPattern: $0) } + [0]) != nil
    }
    return false
}

/// A picture scaled down to about 1600 px on its long side, so a large photo stays light.
private func decodePicture(_ bytes: Data) -> UIImage? {
    guard let source = CGImageSourceCreateWithData(bytes as CFData, nil) else { return nil }
    let options: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: 1600,
    ]
    guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
    return UIImage(cgImage: image)
}

/// A PDF's pages, scrolled in place; PDFKit selects and copies their text.
private struct PdfPages: View {
    let document: PDFDocument

    var body: some View {
        let total = document.pageCount
        let text = document.string ?? ""
        VStack(alignment: .leading, spacing: 8) {
            Text(Lp(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? "itm_pdf_no_text" : "itm_pdf_hint", total))
                .font(.kcLabel).foregroundStyle(Palette.mute)
            if !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                QuietButton(L("itm_copy_all_text")) {
                    Clipboard.copy(text, secret: true, toast: false)
                    Toaster.shared.show(L("itm_text_copied"))
                }
            }
            PdfKitView(document: document)
                .frame(height: 520)
                .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).stroke(Palette.line, lineWidth: 1))
        }
        .padding(12)
    }
}

private struct PdfKitView: UIViewRepresentable {
    let document: PDFDocument

    func makeUIView(context: Context) -> PDFView {
        let view = PDFView()
        view.document = document
        view.autoScales = true
        view.displayMode = .singleContinuous
        view.displayDirection = .vertical
        view.backgroundColor = UIColor(Palette.field)
        return view
    }

    func updateUIView(_ view: PDFView, context: Context) {
        if view.document !== document { view.document = document }
    }
}
