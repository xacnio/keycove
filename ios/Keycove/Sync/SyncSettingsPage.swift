import SwiftUI
import UniformTypeIdentifiers
import KeycoveCore

/// Settings → Sync and backup: Google Drive (connect, sync now, disconnect) and backup files (save one, bring one in).
/// (Android's `SyncPage` and `DrivePanel`.)
struct SyncSettingsPage: View {
    @ObservedObject private var sync = CloudSync.shared
    @EnvironmentObject private var session: Session
    @Environment(\.look) private var look

    @State private var connecting = false
    @State private var backup: BackupFile?
    @State private var saving = false
    @State private var merging = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                Text(L("settings_sync_intro")).font(.kcCallout).foregroundStyle(Palette.dim)

                VStack(alignment: .leading, spacing: 6) {
                    SectionLabel(L("google_drive"))
                    drivePanel
                    Note(text: L("settings_sync_note"), color: Palette.mute)
                }

                VStack(alignment: .leading, spacing: 6) {
                    SectionLabel(L("settings_backup_files"))
                    Panel {
                        SyncRow(title: L("save_backup"), subtitle: L("save_backup_text"), symbol: "square.and.arrow.down", tint: look.accentText, action: save) {
                            chevron
                        }
                        RowDivider()
                        SyncRow(title: L("merge_backup"), subtitle: L("merge_backup_text"), symbol: "square.and.arrow.up", tint: look.accentText, action: { merging = true }) {
                            chevron
                        }
                    }
                    Note(text: L("settings_backup_note"), color: Palette.mute)
                }
            }
            .padding(16)
        }
        .navigationTitle(L("settings_sync_backup"))
        .navigationBarTitleDisplayMode(.inline)
        .keycoveScreen()
        .fileExporter(isPresented: $saving, document: backup, contentType: .data, defaultFilename: backupName) { result in
            switch result {
            case .success: Toaster.shared.show(L("backup_saved"))
            case .failure(let error): Toaster.shared.show(error.localizedDescription)
            }
            backup = nil
        }
        .fileImporter(isPresented: $merging, allowedContentTypes: [.data]) { result in
            if case .success(let url) = result { merge(url) }
        }
    }

    private var chevron: some View {
        Image(systemName: "chevron.right").font(.system(size: 13, weight: .semibold)).foregroundStyle(Palette.mute)
    }

    // MARK: Google Drive

    @ViewBuilder
    private var drivePanel: some View {
        let status = sync.status
        Panel {
            if !status.connected {
                SyncRow(title: L("drive_connect"), subtitle: L("drive_connect_text"), symbol: "icloud.and.arrow.up", tint: look.accentText, enabled: !connecting, action: connect) {
                    if connecting { ProgressView() } else { chevron }
                }
            } else {
                let problem = status.error != nil && !status.busy
                SyncRow(
                    title: L("google_drive"),
                    subtitle: status.email.isEmpty ? nil : status.email,
                    detail: line(status),
                    detailColor: problem ? Palette.warn : Palette.mute,
                    symbol: "checkmark.icloud",
                    tint: problem ? Palette.warn : Palette.success
                )
                RowDivider()
                SyncRow(
                    title: L(status.needsSignIn ? "drive_allow_again" : "drive_sync_now"),
                    symbol: status.needsSignIn ? "key" : "arrow.triangle.2.circlepath",
                    tint: look.accentText,
                    enabled: !status.busy,
                    action: { if status.needsSignIn { connect() } else { sync.now() } }
                ) {
                    if status.busy { ProgressView() }
                }
                RowDivider()
                SyncRow(
                    title: L("drive_disconnect"),
                    subtitle: L("settings_drive_disconnect_text"),
                    symbol: "link.badge.plus",
                    tint: Palette.danger,
                    titleColor: Palette.danger,
                    action: { sync.disconnect() }
                )
            }
        }
    }

    private func line(_ status: CloudSync.Status) -> String {
        if status.busy { return L("drive_syncing") }
        if let error = status.error { return error }
        if status.lastSync > 0 { return L("drive_last_sync", relativeTime(status.lastSync)) }
        return L("drive_never")
    }

    private func connect() {
        connecting = true
        Task {
            defer { connecting = false }
            do {
                let token = try await sync.signIn()
                if let failed = await sync.connected(token: token) { Toaster.shared.show(failed) }
            } catch is CancellationError {
                // The person backed out.
            } catch {
                Toaster.shared.show(describe(error))
            }
        }
    }

    // MARK: Backup files

    private var backupName: String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        return "Keycove-backup-\(formatter.string(from: Date())).kcbackup"
    }

    private func save() {
        Task {
            do {
                let bytes = try await session.work { try KeycoveCore.exportBackup() }
                backup = BackupFile(data: bytes)
                saving = true
            } catch {
                Toaster.shared.show(describe(error))
            }
        }
    }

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
}

/// A backup file to hand to the system's save sheet.
private struct BackupFile: FileDocument {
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

/// A row of a settings panel: an icon in a tinted square, a title and its lines, something on the right.
private struct SyncRow<Trailing: View>: View {
    let title: String
    var subtitle: String?
    var detail: String?
    var detailColor: Color = Palette.mute
    let symbol: String
    let tint: Color
    var titleColor: Color = Palette.text
    var enabled = true
    var action: (() -> Void)?
    private let trailing: Trailing

    init(
        title: String, subtitle: String? = nil, detail: String? = nil, detailColor: Color = Palette.mute,
        symbol: String, tint: Color, titleColor: Color = Palette.text, enabled: Bool = true,
        action: (() -> Void)? = nil, @ViewBuilder trailing: () -> Trailing
    ) {
        self.title = title
        self.subtitle = subtitle
        self.detail = detail
        self.detailColor = detailColor
        self.symbol = symbol
        self.tint = tint
        self.titleColor = titleColor
        self.enabled = enabled
        self.action = action
        self.trailing = trailing()
    }

    var body: some View {
        if let action {
            Button(action: action) { row }.buttonStyle(.plain).disabled(!enabled)
        } else {
            row
        }
    }

    private var row: some View {
        HStack(spacing: 14) {
            Image(systemName: symbol)
                .font(.system(size: 15, weight: .medium))
                .foregroundStyle(tint)
                .frame(width: 32, height: 32)
                .background(RoundedRectangle(cornerRadius: 9, style: .continuous).fill(tint.opacity(0.15)))
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.kcBodyMedium).foregroundStyle(enabled ? titleColor : Palette.mute)
                if let subtitle {
                    Text(subtitle).font(.kcCaption).foregroundStyle(Palette.mute).multilineTextAlignment(.leading)
                }
                if let detail {
                    Text(detail).font(.kcCaption).foregroundStyle(detailColor).multilineTextAlignment(.leading)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            trailing
        }
        .padding(.horizontal, 16).padding(.vertical, 12)
        .frame(minHeight: 60)
        .contentShape(Rectangle())
    }
}

extension SyncRow where Trailing == EmptyView {
    init(
        title: String, subtitle: String? = nil, detail: String? = nil, detailColor: Color = Palette.mute,
        symbol: String, tint: Color, titleColor: Color = Palette.text, enabled: Bool = true,
        action: (() -> Void)? = nil
    ) {
        self.init(
            title: title, subtitle: subtitle, detail: detail, detailColor: detailColor, symbol: symbol, tint: tint,
            titleColor: titleColor, enabled: enabled, action: action
        ) { EmptyView() }
    }
}
