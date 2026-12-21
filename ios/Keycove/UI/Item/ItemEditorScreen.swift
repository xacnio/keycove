import SwiftUI
import UniformTypeIdentifiers
import KeycoveCore

/// The sheets the editor opens from its fields.
enum EditorSheet: Identifiable {
    case kind, field, app

    var id: Int {
        switch self {
        case .kind: return 0
        case .field: return 1
        case .app: return 2
        }
    }
}

/// Key files bigger than this are refused, as in the library.
private let maxKeyFile = 1024 * 1024

/// The editor for every kind, driven by the kind's `EditorField`s as the desktop's form is:
/// a new item of `kind` when `id` is nil, otherwise the saved item.
@MainActor
struct ItemEditorScreen: View {
    let id: String?
    let kind: String?
    /// A new login joins this site's: its name and address come filled in.
    var site: String? = nil
    /// A new item started from a tag's list: it carries the tag.
    var tag: String? = nil
    /// A new item started from Favorites: it starts as one.
    var favorite = false

    @EnvironmentObject private var session: Session
    @EnvironmentObject private var router: Router
    @Environment(\.look) private var look
    @StateObject private var model = EditorModel()
    @State private var sheet: EditorSheet?
    @State private var generator = false
    @State private var confirmDiscard = false
    @State private var importing = false
    @State private var fileFor: String?

    var body: some View {
        Group {
            if let form = model.form, let info = model.info {
                editor(form: form, info: info)
            } else {
                Centered {
                    if let failure = model.loadError {
                        Text(failure).font(.kcBody).foregroundStyle(Palette.dim)
                    } else {
                        ProgressView().tint(look.accent)
                    }
                }
            }
        }
        .keycoveScreen()
        .navigationTitle(L(id == nil ? "itm_new_item" : "itm_edit_item"))
        .navigationBarTitleDisplayMode(.inline)
        .navigationBarBackButtonHidden(true)
        .toolbar {
            ToolbarItem(placement: .cancellationAction) {
                Button(L("cancel")) { leave() }.tint(look.accentText)
            }
        }
        .task { await model.load(id: id, kind: kind, site: site, tag: tag, favorite: favorite, session: session) }
        .sheet(item: $sheet) { which in
            Group {
                switch which {
                case .kind:
                    KindPickerSheet(current: model.form?.kind ?? "") { model.switchKind($0) }
                case .field:
                    FieldKindPicker(kinds: model.fieldKinds) { picked in
                        if var next = model.form {
                            next.customFields.append(CustomFieldInput(name: "", value: "", kind: picked.key))
                            model.set(next)
                        }
                        sheet = nil
                    }
                case .app:
                    AddAppSheet(platforms: model.platforms, linked: model.form?.apps ?? []) { link in
                        if var next = model.form {
                            next.apps.append(link)
                            // A login without a title yet takes the app's name, as one saved in that app does.
                            if next.title.trimmingCharacters(in: .whitespaces).isEmpty, !link.name.isEmpty {
                                next.title = link.name
                            }
                            model.set(next)
                        }
                    }
                }
            }
            .sheetLook([.medium, .large], background: Palette.surface)
        }
        .sheet(isPresented: $generator) {
            PasswordGeneratorSheet { password in
                if var next = model.form {
                    next.password = password
                    model.set(next)
                }
            }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.item], allowsMultipleSelection: false) { result in
            guard let key = fileFor else { return }
            fileFor = nil
            if case .success(let urls) = result, let url = urls.first {
                Task { await load(file: url, into: key) }
            }
        }
        .alert(L("itm_discard_q"), isPresented: $confirmDiscard) {
            Button(L("itm_discard"), role: .destructive) { router.pop() }
            Button(L("itm_keep_editing"), role: .cancel) {}
        } message: {
            Text(L("itm_discard_text"))
        }
    }

    private func leave() {
        if model.dirty { confirmDiscard = true } else { router.pop() }
    }

    /// Saving failed on a text field of the form: it shows the words itself, so the banner doesn't repeat them.
    private func marksField(_ info: KindInfo) -> Bool {
        guard let key = model.problemKey else { return false }
        // The addresses and the choices have no text field of their own (`FormRow`).
        return key != "url" && info.fields.contains { $0.key == key && $0.style != "choice" }
    }

    private func editor(form: ItemInput, info: KindInfo) -> some View {
        ScrollViewReader { proxy in
            editorScroll(form: form, info: info)
                .onChangeCompat(of: model.problemKey) { _, key in
                    // The field saving failed on comes into view (its row's id, see `EditorFields`).
                    guard let key, info.fields.contains(where: { $0.key == key }) else { return }
                    withAnimation { proxy.scrollTo("\(form.kind).\(key)", anchor: .center) }
                }
        }
    }

    private func editorScroll(form: ItemInput, info: KindInfo) -> some View {
        ScrollView {
            VStack(spacing: 12) {
                if id == nil { KindButton(info: info) { sheet = .kind } }
                EditorFields(
                    model: model, form: form, info: info,
                    onGenerate: { generator = true },
                    onLoadFile: { key in
                        fileFor = key
                        importing = true
                    },
                    onSheet: { sheet = $0 }
                )
            }
            .padding(.horizontal, 20)
            .padding(.top, 8)
            .padding(.bottom, 16)
            .readableWidth()
        }
        .dismissesKeyboardOnScroll()
        .safeAreaInset(edge: .bottom, spacing: 0) {
            VStack(spacing: 8) {
                if let error = model.error, !marksField(info) {
                    Banner(text: error, color: Palette.danger, symbol: "exclamationmark.circle")
                }
                PrimaryButton(title: L("save"), busy: model.busy) {
                    Task { await save() }
                }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 10)
            .background(.ultraThinMaterial)
            .overlay(alignment: .top) { Rectangle().fill(Palette.line).frame(height: 1) }
        }
    }

    private func save() async {
        guard let saved = await model.save(session: session) else { return }
        if id == nil { router.replaceTop(with: .detail(saved)) } else { router.pop() }
    }

    /// Reads a key or certificate file into the field it was picked for.
    private func load(file url: URL, into key: String) async {
        let opened = url.startAccessingSecurityScopedResource()
        defer { if opened { url.stopAccessingSecurityScopedResource() } }
        let certificate = model.form?.kind == "certificate" && key != "value.private_key"
        let name = url.lastPathComponent
        do {
            let bytes: Data? = try await session.work {
                let handle = try FileHandle(forReadingFrom: url)
                defer { try? handle.close() }
                let data = try handle.read(upToCount: maxKeyFile + 1) ?? Data()
                return data.count > maxKeyFile ? nil : data
            }
            guard let bytes else {
                Toaster.shared.show(L("itm_file_too_large"))
                return
            }
            let ext = (name as NSString).pathExtension.lowercased()
            let text = try await session.work { try KeycoveCore.keyFileText(bytes: bytes, extension: ext, certificate: certificate) }
            if let current = model.form { model.set(current.write(key, text)) }
        } catch {
            Toaster.shared.show(L("itm_file_failed", describe(error)))
        }
    }
}

/// What a new item is: its kind's glyph and name; a tap brings up every kind in a sheet.
private struct KindButton: View {
    let info: KindInfo
    let action: () -> Void
    @Environment(\.look) private var look

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                Image(systemName: glyphSymbol(info.glyph))
                    .font(.system(size: 20))
                    .foregroundStyle(Palette.dim)
                    .frame(width: 30)
                VStack(alignment: .leading, spacing: 1) {
                    Text(L("itm_kind")).font(.kcLabel).foregroundStyle(Palette.mute)
                    Text(info.name).font(.kcHeadline).foregroundStyle(Palette.text).lineLimit(1)
                }
                Spacer(minLength: 8)
                Text(L("itm_change_kind")).font(.kcLabel).foregroundStyle(look.accentText)
                Image(systemName: "chevron.down").font(.system(size: 13, weight: .semibold)).foregroundStyle(look.accentText)
            }
            .padding(.horizontal, 12).padding(.vertical, 10)
            .glass(RoundedRectangle(cornerRadius: 16, style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}
