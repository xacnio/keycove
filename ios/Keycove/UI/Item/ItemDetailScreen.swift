import SwiftUI
import UniformTypeIdentifiers
import KeycoveCore

/// One item, everything about it: its rows by style, its card, code, files and history.
@MainActor
struct ItemDetailScreen: View {
    let id: String

    @EnvironmentObject private var session: Session
    @EnvironmentObject private var router: Router
    @Environment(\.look) private var look
    @StateObject private var context = DetailContext()
    @State private var full: ItemFull?
    @State private var failure: String?
    @State private var locked = false
    @State private var confirmTrash = false
    @State private var confirmDelete = false
    @State private var picking = false

    var body: some View {
        Group {
            if let full {
                ItemDetailBody(
                    id: id, full: full, context: context, files: fileActions,
                    onChanged: { Task { await reload() } },
                    onLinked: { trashed in if trashed { router.pop() } else { Task { await reload() } } },
                    onTag: { tag in router.push(.category(HomeCategory.tag(tag))) },
                    onUnarchive: { setArchived(false) }
                )
            } else if let failure {
                Centered {
                    Image(systemName: "lock").font(.system(size: 34)).foregroundStyle(Palette.mute)
                    Text(failure).font(.kcBody).foregroundStyle(Palette.dim)
                    if locked {
                        PrimaryButton(title: L("tools_section_unlock")) { router.push(.section) }
                            .padding(.top, 8)
                    }
                }
            } else {
                Centered { ProgressView().tint(look.accent) }
            }
        }
        .keycoveScreen()
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { toolbar }
        .onAppear {
            context.itemId = id
            Task { await reload() }
        }
        .fileImporter(isPresented: $picking, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            if case .success(let urls) = result, !urls.isEmpty { Task { await attach(urls) } }
        }
        .fileExporter(
            isPresented: Binding(get: { context.export != nil }, set: { if !$0 { context.export = nil } }),
            document: ItemExportDocument(data: context.export?.data ?? Data()),
            contentType: .data,
            defaultFilename: context.export?.name
        ) { result in
            switch result {
            case .success: Toaster.shared.show(L("itm_saved_file"))
            case .failure(let error): Toaster.shared.show(L("itm_save_failed", describe(error)))
            }
        }
        .alert(L("move_to_trash_q"), isPresented: $confirmTrash) {
            Button(L("move_to_trash"), role: .destructive) { trash() }
            Button(L("cancel"), role: .cancel) {}
        } message: {
            Text(L("move_to_trash_text", full?.item.title ?? ""))
        }
        .alert(L("itm_delete_forever_q"), isPresented: $confirmDelete) {
            Button(L("itm_delete_forever"), role: .destructive) { deleteForever() }
            Button(L("cancel"), role: .cancel) {}
        } message: {
            Text(L("itm_delete_forever_text", full?.item.title ?? ""))
        }
    }

    // MARK: Toolbar

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        ToolbarItemGroup(placement: .topBarTrailing) {
            if let item = full?.item {
                if !item.trashed {
                    barButton("paperclip", label: L("itm_add_file"), color: Palette.dim) { picking = true }
                    barButton(item.favorite ? "star.fill" : "star", label: L("favorite"), color: item.favorite ? Palette.warn : Palette.dim) {
                        _ = try? KeycoveCore.setFavorite(id: id, favorite: !item.favorite)
                        session.reload()
                        Task { await reload() }
                    }
                    // Archive and the trash: what puts the item out of the way, in one menu.
                    Menu {
                        Button {
                            setArchived(!item.archived)
                        } label: {
                            Label(L(item.archived ? "unarchive_action" : "archive_action"), systemImage: item.archived ? "tray.and.arrow.up" : "archivebox")
                        }
                        Button(role: .destructive) { confirmTrash = true } label: {
                            Label(L("move_to_trash"), systemImage: "trash")
                        }
                    } label: {
                        Image(systemName: "ellipsis.circle").foregroundStyle(Palette.dim)
                    }
                    .accessibilityLabel(L("home_more"))
                    // Passkeys and documents are only shown (the core's `KindInfo.editable`).
                    if KeycoveCore.kindInfo(kind: item.kind)?.editable ?? false {
                        barButton("pencil", label: L("edit"), color: look.accentText) { router.push(.edit(id)) }
                    }
                } else {
                    barButton("arrow.uturn.backward", label: L("itm_restore"), color: look.accentText) {
                        _ = try? KeycoveCore.restoreItem(id: id)
                        session.reload()
                        Task { await reload() }
                    }
                    barButton("trash.slash", label: L("itm_delete_forever"), color: Palette.danger) { confirmDelete = true }
                }
            }
        }
    }

    private func barButton(_ symbol: String, label: String, color: Color, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).foregroundStyle(color)
        }
        .accessibilityLabel(label)
    }

    // MARK: Loading and actions

    private func reload() async {
        let target = id
        do {
            full = try await session.work { try KeycoveCore.itemFull(id: target) }
            failure = nil
            locked = false
        } catch {
            let text = describe(error)
            failure = text.isEmpty ? L("itm_cant_open") : text
            locked = (try? KeycoveCore.sectionState()) == "locked"
        }
    }

    /// Into the archive or out of it; the page stays, with the archive's banner when it went in.
    private func setArchived(_ archived: Bool) {
        guard let item = full?.item else { return }
        HomeActions.setArchived(item, archived)
        Task { await reload() }
    }

    private func trash() {
        do {
            try KeycoveCore.trashItem(id: id)
            session.reload()
            router.pop()
        } catch {
            Toaster.shared.show(describe(error))
        }
    }

    private func deleteForever() {
        do {
            try KeycoveCore.deleteItem(id: id)
            session.reload()
            router.pop()
        } catch {
            Toaster.shared.show(describe(error))
        }
    }

    private var fileActions: FileActions {
        FileActions(
            add: { picking = true },
            save: { file in Task { await save(file) } },
            remove: { file in Task { await remove(file) } }
        )
    }

    private func attach(_ urls: [URL]) async {
        let target = id
        let outcome = await importPickedFiles(urls, session: session) { name, bytes in
            try KeycoveCore.attachFile(itemId: target, name: name, bytes: bytes).id
        }
        session.reload()
        await reload()
        if let failed = outcome.failed {
            Toaster.shared.show(failed)
        } else if outcome.added > 0 {
            Toaster.shared.show(Lp("itm_files_added", outcome.added))
        }
    }

    /// Reads the file out of the vault; the system's "save as" picks where it goes.
    private func save(_ file: FileInfo) async {
        let target = id, fileId = file.id
        do {
            let bytes = try await session.work { try KeycoveCore.readFile(itemId: target, fileId: fileId) }
            context.saveFile(name: file.name, data: bytes)
        } catch {
            Toaster.shared.show(L("itm_save_failed", describe(error)))
        }
    }

    private func remove(_ file: FileInfo) async {
        let target = id, fileId = file.id
        do {
            try await session.work { try KeycoveCore.removeFile(itemId: target, fileId: fileId) }
            session.reload()
            await reload()
            Toaster.shared.show(L("itm_file_removed"))
        } catch {
            Toaster.shared.show(describe(error))
        }
    }
}

// MARK: - The page

/// What a panel of the page holds, in order.
private enum DetailPart: Identifiable {
    case certificate(CertificateInfo)
    case field(Field)
    case totp
    case backupCodes
    case history
    case apps

    var id: String {
        switch self {
        case .certificate: return "certificate"
        case .field(let field): return "field." + field.key
        case .totp: return "totp"
        case .backupCodes: return "backup_codes"
        case .history: return "history"
        case .apps: return "apps"
        }
    }
}

private struct ItemDetailBody: View {
    let id: String
    let full: ItemFull
    @ObservedObject var context: DetailContext
    let files: FileActions
    let onChanged: () -> Void
    let onLinked: (Bool) -> Void
    /// A tag chip was tapped: that tag's list.
    let onTag: (String) -> Void
    let onUnarchive: () -> Void

    /// The two panels of rows, in the order the core gives (`Field.panel`): values (then the one-time code, backup codes
    /// and history) and the person's own fields; then addresses (then the app links) and notes.
    private func groups(item: Item) -> (one: [DetailPart], two: [DetailPart]) {
        let showsCard = item.kind == "card"
        let rows = full.rows.filter { !(showsCard && $0.key.hasPrefix("card.")) }
        let later: Set<String> = ["fields", "addresses", "notes"]
        let values = rows.filter { !later.contains($0.panel) }.map { DetailPart.field($0) }
        let custom = rows.filter { $0.panel == "fields" }.map { DetailPart.field($0) }
        let addresses = rows.filter { $0.panel == "addresses" }.map { DetailPart.field($0) }
        let notes = rows.filter { $0.panel == "notes" }.map { DetailPart.field($0) }

        var one: [DetailPart] = []
        if let certificate = full.certificate, certificate.error == nil { one.append(.certificate(certificate)) }
        one += values
        if item.hasTotp { one.append(.totp) }
        if !full.backupCodes.isEmpty { one.append(.backupCodes) }
        if !full.passwordHistory.isEmpty { one.append(.history) }
        one += custom

        var two: [DetailPart] = addresses
        if !full.input.apps.isEmpty { two.append(.apps) }
        two += notes
        return (one, two)
    }

    var body: some View {
        let item = full.item
        let kind = KeycoveCore.kindInfo(kind: item.kind)
        let showsCard = item.kind == "card"
        let panels = groups(item: item)
        let groupOne = panels.one
        let groupTwo = panels.two

        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                header(item: item, kind: kind)
                if item.archived && !item.trashed { archiveBanner }
                if !item.tags.isEmpty {
                    ItemFlow(spacing: 6, lineSpacing: 6) {
                        ForEach(item.tags, id: \.self) { tag in
                            Button { onTag(tag) } label: { StatusChip(text: "#\(tag)", color: Palette.dim) }
                                .buttonStyle(.plain)
                                .disabled(item.trashed)
                        }
                    }
                }
                if let renewal = full.renewal, !item.trashed, !item.archived {
                    RenewalRow(id: id, renewal: renewal, onChanged: onChanged)
                }
                if showsCard { CardSection(full: full, context: context) }
                if !groupOne.isEmpty { partsPanel(groupOne) }
                if !groupTwo.isEmpty { partsPanel(groupTwo) }
                LinkPanel(item: item, onLinked: onLinked)
                if !full.files.isEmpty {
                    FilesPanel(
                        files: full.files, trashed: item.trashed, actions: files,
                        itemId: id, previewOf: item.kind == "document" ? id : nil
                    )
                }
                revision(item: item)
            }
            .padding(.horizontal, 16)
            .padding(.bottom, 24)
            .readableWidth()
        }
    }

    /// "In the archive: …" with the way back out.
    private var archiveBanner: some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        return HStack(alignment: .center, spacing: 10) {
            Image(systemName: "archivebox").font(.system(size: 16)).foregroundStyle(Palette.dim)
            Text(L("archive_banner")).font(.kcCallout).foregroundStyle(Palette.dim)
                .frame(maxWidth: .infinity, alignment: .leading)
            QuietButton(L("unarchive_action"), action: onUnarchive)
        }
        .padding(.leading, 14).padding(.trailing, 6).padding(.vertical, 6)
        .background(shape.fill(Palette.ink(0.04)))
        .overlay(shape.stroke(Palette.line, lineWidth: 1))
    }

    private func header(item: Item, kind: KindInfo?) -> some View {
        let name = kind?.name ?? ""
        let line = item.kind == "authenticator" && !item.subtitle.isEmpty ? "\(name) · \(item.subtitle)" : name
        return HStack(spacing: 14) {
            // The site's icon when it has one, as the list shows it.
            HomeItemBadge(item: item, size: 52)
            VStack(alignment: .leading, spacing: 2) {
                Text(item.title.trimmingCharacters(in: .whitespaces).isEmpty ? L("untitled") : item.title)
                    .font(.kcTitle).foregroundStyle(Palette.text)
                Text(line).font(.kcCallout).foregroundStyle(Palette.mute)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func partsPanel(_ parts: [DetailPart]) -> some View {
        Panel {
            ForEach(Array(parts.enumerated()), id: \.element.id) { index, part in
                if index > 0 { RowDivider() }
                partView(part)
            }
        }
    }

    @ViewBuilder private func partView(_ part: DetailPart) -> some View {
        switch part {
        case .certificate(let info): DetailCertificateStatus(info: info)
        case .field(let field): DetailFieldRow(field: field, full: full, context: context)
        case .totp: DetailTotpRow(id: id, context: context)
        case .backupCodes: DetailBackupCodesRow(id: id, codes: full.backupCodes, context: context, onChanged: onChanged)
        case .history: DetailHistoryRow(history: full.passwordHistory, context: context)
        case .apps: DetailAppsRow(apps: full.input.apps)
        }
    }

    private func revision(item: Item) -> some View {
        var line = relativeTime(item.updatedAt) + " · " + Lp("ios_versions", Int(full.revision))
        if item.kind == "login" && !item.autofill { line += " · " + L("itm_autofill_off") }
        return HStack(spacing: 6) {
            Image(systemName: "clock.arrow.circlepath").font(.system(size: 12)).foregroundStyle(Palette.mute)
            Text(line).font(.kcLabel).foregroundStyle(Palette.mute)
        }
        .padding(.horizontal, 4)
    }
}
