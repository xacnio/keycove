import SwiftUI
import UniformTypeIdentifiers
import KeycoveCore

/// Settings → Import: another manager's export file into the vault, and a Keycove backup's changes merged in.
/// (Android's `TransferPage`, the desktop's Import.) The picked file is copied into the app's temporary folder for the
/// library to read, and that copy is deleted as soon as it has been read; the secrets stay in the library until the
/// import is confirmed.
struct ImportSettingsPage: View {
    @EnvironmentObject private var session: Session

    @State private var picking = false
    @State private var reading = false
    /// The file the person picked, kept to offer deleting it once its items are in.
    @State private var source: URL?
    @State private var copy: URL?
    @State private var asking: PasswordAsk?
    @State private var preview: PreviewShown?
    @State private var offerDelete = false
    /// What the file picker is for: a Keycove backup to merge in, or another app's export.
    @State private var pickingBackup = false

    var body: some View {
        PrefPage(title: L("import_title")) {
            PrefGroup(note: L("import_note")) {
                PrefRow(
                    title: L("import_from_file"),
                    subtitle: L("import_from_file_text"),
                    symbol: "square.and.arrow.down.on.square",
                    tint: Color(rgb: 0x14B8A6),
                    action: {
                        pickingBackup = false
                        picking = true
                    }
                ) {
                    if reading { ProgressView() } else { PrefChevron() }
                }
            }

            // A Keycove backup file's changes, merged into this vault (was under Sync and backup).
            PrefGroup(L("settings_backup_files")) {
                PrefRow(
                    title: L("merge_backup"),
                    subtitle: L("merge_backup_text"),
                    symbol: "square.and.arrow.up",
                    tint: Color(rgb: 0x14B8A6),
                    action: {
                        pickingBackup = true
                        picking = true
                    }
                ) {
                    PrefChevron()
                }
            }
        }
        // One picker for both: two file importers in one screen get in each other's way.
        .fileImporter(
            isPresented: $picking, allowedContentTypes: [pickingBackup ? UTType.data : UTType.item], allowsMultipleSelection: false
        ) { result in
            guard case .success(let urls) = result, let url = urls.first else { return }
            if pickingBackup { merge(url) } else { pick(url) }
        }
        // Dismissed by hand (not by giving a password, which reads the file again): forget the file.
        .sheet(item: $asking, onDismiss: { if preview == nil && asking == nil && !reading { finish() } }) { ask in
            FilePasswordSheet(prompt: ask.prompt, label: ask.label, wrong: ask.wrong) { password in
                open(password: password)
                asking = nil
            }
        }
        .sheet(item: $preview, onDismiss: { if !offerDelete { KeycoveCore.importCancel() } }) { shown in
            ImportPreviewSheet(preview: shown.preview) { skip in
                try await commit(skip: skip, plaintext: shown.preview.plaintext)
            }
        }
        .alert(L("import_delete_title"), isPresented: $offerDelete) {
            Button(L("import_delete"), role: .destructive) { deleteSource() }
            Button(L("import_keep"), role: .cancel) { source = nil }
        } message: {
            Text(L("import_delete_text"))
        }
    }

    // MARK: Backup merge

    private func merge(_ url: URL) {
        Task {
            let opened = url.startAccessingSecurityScopedResource()
            defer { if opened { url.stopAccessingSecurityScopedResource() } }
            do {
                let bytes = try Data(contentsOf: url)
                let summary = try await session.work { try KeycoveCore.mergeBackup(backup: bytes) }
                session.reload()
                Toaster.shared.show(L("merge_done", Int32(summary.added), Int32(summary.updated), Int32(summary.removed)))
            } catch {
                Toaster.shared.show(describe(error))
            }
        }
    }

    // MARK: Import

    private func pick(_ url: URL) {
        source = url
        reading = true
        Task { @MainActor in
            do {
                copy = try copyToTemporary(url)
                open(password: nil)
            } catch {
                reading = false
                finish()
                Toaster.shared.show(describe(error))
            }
        }
    }

    private func open(password: Data?) {
        guard let file = copy else { return }
        reading = true
        Task { @MainActor in
            defer { reading = false }
            do {
                let step = try await session.work { try KeycoveCore.importOpen(path: file.path, password: password) }
                switch step {
                case .needsPassword(let prompt, let label, let wrong):
                    asking = PasswordAsk(prompt: prompt, label: label, wrong: wrong)
                case .ready(let read):
                    // Read into memory: the plaintext copy is no longer needed.
                    removeCopy()
                    preview = PreviewShown(preview: read)
                }
            } catch {
                finish()
                Toaster.shared.show(describe(error))
            }
        }
    }

    private func commit(skip: Bool, plaintext: Bool) async throws {
        let result = try await session.work { try KeycoveCore.importCommit(skipDuplicates: skip) }
        session.reload()
        var text = Lp("import_done", Int(result.added))
        if result.failedFiles > 0 { text += " · " + Lp("import_files_failed", Int(result.failedFiles)) }
        Toaster.shared.show(text)
        if plaintext && source != nil {
            offerDelete = true
        } else {
            source = nil
        }
        preview = nil
    }

    private func deleteSource() {
        guard let url = source else { return }
        source = nil
        let opened = url.startAccessingSecurityScopedResource()
        defer { if opened { url.stopAccessingSecurityScopedResource() } }
        do {
            try FileManager.default.removeItem(at: url)
            Toaster.shared.show(L("import_deleted"))
        } catch {
            Toaster.shared.show(L("import_delete_failed"))
        }
    }

    private func finish() {
        KeycoveCore.importCancel()
        removeCopy()
        asking = nil
    }

    private func removeCopy() {
        if let copy { shred(copy) }
        copy = nil
    }
}

/// Settings → Export: the vault out as an encrypted backup or a plaintext CSV. (Android's `TransferPage`, the desktop's
/// Export.)
struct ExportSettingsPage: View {
    @State private var exporting = false
    @State private var csv: CsvDocument?
    @State private var csvCount = 0
    @State private var savingCsv = false
    @State private var backup: BackupFile?
    @State private var savingBackup = false
    @State private var backingUp = false

    var body: some View {
        PrefPage(title: L("export_title")) {
            PrefGroup(note: L("export_note")) {
                PrefRow(
                    title: L("save_backup"),
                    subtitle: L("save_backup_text"),
                    symbol: "lock.doc",
                    tint: Color(rgb: 0x22C55E),
                    action: { backingUp = true }
                ) {
                    PrefChevron()
                }
                PrefRow(
                    title: L("export_csv"),
                    subtitle: L("export_csv_text"),
                    symbol: "tablecells",
                    tint: PrefHue.tools,
                    action: { exporting = true }
                ) {
                    PrefChevron()
                }
            }
            .sheet(isPresented: $backingUp) {
                BackupPasswordSheet { bytes in
                    backup = BackupFile(data: bytes)
                    backingUp = false
                    // The save sheet comes up once this one has gone.
                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { savingBackup = true }
                }
            }
            // On its own view: two save sheets on one view get in each other's way.
            .fileExporter(isPresented: $savingBackup, document: backup, contentType: .data, defaultFilename: backupName) { result in
                switch result {
                case .success: Toaster.shared.show(L("backup_saved"))
                case .failure(let error): Toaster.shared.show(error.localizedDescription)
                }
                backup = nil
            }

            // Where a backup file opens (was under Sync and backup).
            PrefFootnote(L("settings_backup_note"))
        }
        .sheet(isPresented: $exporting) {
            CsvPasswordSheet { export in
                csv = CsvDocument(data: export.bytes)
                csvCount = Int(export.count)
                exporting = false
                // The save sheet comes up once this one has gone.
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { savingCsv = true }
            }
        }
        .fileExporter(isPresented: $savingCsv, document: csv, contentType: .commaSeparatedText, defaultFilename: csvName) { result in
            switch result {
            case .success: Toaster.shared.show(Lp("export_csv_done", csvCount))
            case .failure(let error): Toaster.shared.show(error.localizedDescription)
            }
            csv = nil
        }
    }

    private var csvName: String {
        let day = fileNameDay()
        return KeycoveCore.csvFileName(nowMs: day.ms, offsetMinutes: day.offsetMinutes)
    }

    private var backupName: String {
        let day = fileNameDay()
        return KeycoveCore.backupFileName(nowMs: day.ms, offsetMinutes: day.offsetMinutes)
    }
}

/// The CSV handed to the save sheet.
private struct CsvDocument: FileDocument {
    static var readableContentTypes: [UTType] { [.commaSeparatedText] }
    var data: Data

    init(data: Data) { self.data = data }

    init(configuration: ReadConfiguration) throws {
        data = configuration.file.regularFileContents ?? Data()
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: data)
    }
}

private struct PasswordAsk: Identifiable {
    let id = UUID()
    let prompt: String
    let label: String
    let wrong: Bool
}

private struct PreviewShown: Identifiable {
    let id = UUID()
    let preview: ImportPreview
}

/// Copies a picked file into the app's temporary folder, keeping its extension (a Kaspersky `.edb` is told by it).
private func copyToTemporary(_ url: URL) throws -> URL {
    let opened = url.startAccessingSecurityScopedResource()
    defer { if opened { url.stopAccessingSecurityScopedResource() } }
    let dir = FileManager.default.temporaryDirectory.appendingPathComponent("import", isDirectory: true)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    for old in (try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)) ?? [] { shred(old) }
    let ext = url.pathExtension
    let target = dir.appendingPathComponent(ext.isEmpty || ext.count > 8 ? "export" : "export.\(ext)")
    let data = try Data(contentsOf: url)
    try data.write(to: target, options: [.completeFileProtection])
    return target
}

/// Overwrites the plaintext copy before deleting it (the library's `shredFile`: zeros in chunks, never the whole file in
/// memory). Best effort; removing is tried again here if the library couldn't.
private func shred(_ url: URL) {
    do {
        try KeycoveCore.shredFile(path: url.path)
    } catch {
        try? FileManager.default.removeItem(at: url)
    }
}

/// Asks the password of an encrypted export (KeePass, Bitwarden, Kaspersky).
private struct FilePasswordSheet: View {
    let prompt: String
    let label: String
    let wrong: Bool
    let onOpen: (Data) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var password = ""

    var body: some View {
        StackNavigation {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    Text(prompt).font(PrefFont.title).foregroundStyle(Palette.onBackdropText).onBackdrop()
                    KcField(
                        label: label, text: $password, secret: true, contentType: .password,
                        error: wrong ? L("import_wrong_password") : nil, submitLabel: .go, onSubmit: open, autofocus: true
                    )
                    PrimaryButton(title: L("import_open"), enabled: !password.isEmpty, action: open)
                }
                .padding(20)
            }
            .navigationTitle(L("import_password_title"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(L("cancel")) { dismiss() }
                }
            }
            .keycoveScreen()
        }
        .sheetLook([.medium, .large], background: Palette.background)
        .preferredColorScheme(Palette.scheme)
    }

    private func open() {
        guard !password.isEmpty else { return }
        let data = Data(password.utf8)
        password = ""
        onOpen(data)
    }
}

/// What the file holds, before anything is added. Also what another app sent through Credential Exchange
/// (`CredentialExchange.swift`).
struct ImportPreviewSheet: View {
    let preview: ImportPreview
    let onImport: (Bool) async throws -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var skip = true
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        StackNavigation {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    Text(L("import_preview_from", preview.format)).font(PrefFont.title).foregroundStyle(Palette.onBackdropText).onBackdrop()
                    Panel {
                        // In Groups: a builder block takes at most ten views before iOS 17.
                        VStack(spacing: 8) {
                            Group {
                                count("import_total", preview.total, strong: true)
                                count("import_logins", preview.logins)
                                count("import_with_totp", preview.withTotp)
                                count("import_notes", preview.notes)
                                count("import_cards", preview.cards)
                                count("import_identities", preview.identities)
                                count("import_authenticators", preview.authenticators)
                            }
                            Group {
                                count("import_passkeys", preview.passkeys)
                                count("import_documents", preview.documents)
                                count("import_attachments", preview.attachments)
                                count("import_duplicates", preview.duplicates)
                                count("import_skipped", preview.skipped, warn: true)
                                count("import_lost_files", preview.lostFiles, warn: true)
                            }
                        }
                        .padding(16)
                    }
                    if preview.duplicates > 0 {
                        Panel {
                            PrefSwitchRow(
                                title: L("import_skip_duplicates"),
                                symbol: "square.on.square",
                                tint: PrefHue.tools,
                                isOn: $skip
                            )
                        }
                    }
                    if let error {
                        Text(error).font(PrefFont.subtitle).foregroundStyle(Palette.danger).onBackdrop()
                    }
                    PrimaryButton(title: L("import_button"), busy: busy) {
                        busy = true
                        Task { @MainActor in
                            do {
                                try await onImport(skip)
                            } catch {
                                self.error = describe(error)
                            }
                            busy = false
                        }
                    }
                }
                .padding(20)
            }
            .navigationTitle(L("import_preview_title"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(L("cancel")) { dismiss() }.disabled(busy)
                }
            }
            .keycoveScreen()
        }
        .sheetLook([.large], background: Palette.background)
        .preferredColorScheme(Palette.scheme)
        .interactiveDismissDisabled(busy)
    }

    @ViewBuilder
    private func count(_ key: String, _ value: UInt32, strong: Bool = false, warn: Bool = false) -> some View {
        if value > 0 || strong {
            HStack {
                Text(L(key)).font(strong ? PrefFont.title.weight(.semibold) : PrefFont.subtitle).foregroundStyle(strong ? Palette.text : Palette.dim)
                Spacer()
                Text("\(value)").font(strong ? PrefFont.title.weight(.semibold) : PrefFont.subtitle).foregroundStyle(warn ? Palette.danger : Palette.text)
            }
        }
    }
}

/// Asks the master password, then makes the CSV.
/// Asks the master password, then seals the whole vault for a backup file (`onReady` gets its bytes).
struct BackupPasswordSheet: View {
    let onReady: (Data) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var password = ""
    @State private var error: String?
    @State private var busy = false

    var body: some View {
        StackNavigation {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    Text(L("backup_password_text")).font(PrefFont.title).foregroundStyle(Palette.onBackdropText).onBackdrop()
                    KcField(
                        label: L("master_password"), text: $password, secret: true, contentType: .password,
                        error: error, submitLabel: .go, onSubmit: save
                    )
                    PrimaryButton(title: L("export_next"), busy: busy, enabled: !password.isEmpty, action: save)
                }
                .padding(20)
            }
            .navigationTitle(L("save_backup"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(L("cancel")) { dismiss() }
                }
            }
            .keycoveScreen()
        }
        .sheetLook([.medium, .large], background: Palette.background)
        .preferredColorScheme(Palette.scheme)
    }

    private func save() {
        guard !password.isEmpty, !busy else { return }
        busy = true
        error = nil
        let secret = Data(password.utf8)
        let key = Keys.secretKey() ?? ""
        Task { @MainActor in
            do {
                let right = try await Session.shared.work { try KeycoveCore.checkMasterPassword(password: secret, secretKey: key) }
                if right {
                    let bytes = try await Session.shared.work { try KeycoveCore.exportBackup() }
                    password = ""
                    onReady(bytes)
                } else {
                    error = L("wrong_master_password")
                }
            } catch {
                self.error = describe(error)
            }
            busy = false
        }
    }
}

private struct CsvPasswordSheet: View {
    let onReady: (CsvExport) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var password = ""
    @State private var error: String?
    @State private var busy = false

    var body: some View {
        StackNavigation {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    Text(L("export_password_text")).font(PrefFont.title).foregroundStyle(Palette.onBackdropText).onBackdrop()
                    Text(L("export_csv_note")).font(PrefFont.subtitle).foregroundStyle(Palette.warn).onBackdrop()
                    KcField(
                        label: L("master_password"), text: $password, secret: true, contentType: .password,
                        error: error, submitLabel: .go, onSubmit: export
                    )
                    PrimaryButton(title: L("export_next"), busy: busy, enabled: !password.isEmpty, action: export)
                }
                .padding(20)
            }
            .navigationTitle(L("export_password_title"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(L("cancel")) { dismiss() }
                }
            }
            .keycoveScreen()
        }
        .sheetLook([.medium, .large], background: Palette.background)
        .preferredColorScheme(Palette.scheme)
    }

    private func export() {
        guard !password.isEmpty, !busy else { return }
        busy = true
        error = nil
        let secret = Data(password.utf8)
        let key = Keys.secretKey() ?? ""
        Task { @MainActor in
            do {
                let made = try await Session.shared.work { try KeycoveCore.exportCsv(password: secret, secretKey: key) }
                password = ""
                onReady(made)
            } catch {
                self.error = describe(error)
            }
            busy = false
        }
    }
}

/// Now, and this device's offset from UTC: a saved file is named after the local day, and the core writes the name (as
/// every app does, in the language in use).
func fileNameDay() -> (ms: Int64, offsetMinutes: Int32) {
    let now = Date()
    return (Int64(now.timeIntervalSince1970 * 1000), Int32(TimeZone.current.secondsFromGMT(for: now) / 60))
}
