import SwiftUI
import UniformTypeIdentifiers
import KeycoveCore

/// Settings → Sync: the sync provider, Google Drive or iCloud (connect, sync now, disconnect, switch). (Android's
/// `SyncPage` and `DrivePanel`, the desktop's Sync.) Backup files are under Import (bringing one in) and Export (saving one).
struct SyncSettingsPage: View {
    @ObservedObject private var sync = CloudSync.shared
    @Environment(\.look) private var look

    /// The provider being connected, while it is.
    @State private var connecting: CloudProvider?
    /// The provider the person picked in place of the current one, until they confirm.
    @State private var switching: CloudProvider?

    var body: some View {
        PrefPage(title: L("manage_sync")) {
            PrefIntro(L("settings_sync_intro"))

            if let provider = sync.status.provider {
                VStack(alignment: .leading, spacing: 6) {
                    SectionLabel(provider.name)
                    connectedPanel(provider)
                    PrefFootnote(L("settings_sync_note"))
                }
            }

            VStack(alignment: .leading, spacing: 6) {
                SectionLabel(L("cloud_choose_title"))
                choicePanel
                PrefFootnote(L("cloud_choose_text"))
            }
        }
        .alert(
            switching.map { L("cloud_switch_q", $0.name) } ?? "",
            isPresented: Binding(get: { switching != nil }, set: { if !$0 { switching = nil } }),
            presenting: switching
        ) { provider in
            // The alert hands the provider over: `switching` is already cleared when the button runs.
            Button(L("ios_cloud_switch")) { connect(provider) }
            Button(L("cancel"), role: .cancel) {}
        } message: { _ in
            Text(L("cloud_switch_text", sync.status.provider?.name ?? ""))
        }
    }

    private var chevron: some View { PrefChevron() }

    // MARK: The provider

    private func connectedPanel(_ provider: CloudProvider) -> some View {
        let status = sync.status
        let progress = sync.progress
        let problem = status.error != nil && !status.busy && progress == nil
        return Panel {
            PrefRow(
                title: provider.name,
                subtitle: status.email.isEmpty ? nil : status.email,
                detail: line(status, progress),
                detailColor: problem ? Palette.warn : Palette.mute,
                symbol: "checkmark.icloud",
                tint: problem ? Palette.warn : Palette.success
            )
            // The attachments the round moves: how far, and which of how many ("Uploading attachment 2 of 5 · …").
            if let progress {
                VStack(alignment: .leading, spacing: 6) {
                    ProgressView(value: min(max(Double(progress.fraction), 0), 1))
                        .tint(look.accentText)
                    Text(progress.detail)
                        .font(PrefFont.subtitle)
                        .foregroundStyle(Palette.dim)
                        .multilineTextAlignment(.leading)
                }
                .padding(.leading, 14 + PrefSymbol.width + 12)
                .padding(.trailing, 14)
                .padding(.bottom, 12)
                .accessibilityElement(children: .combine)
            }
            PrefDivider()
            PrefRow(
                title: L(status.needsSignIn ? (provider == .google ? "drive_allow_again" : "icloud_sign_in_again") : "drive_sync_now"),
                symbol: status.needsSignIn ? "key" : "arrow.triangle.2.circlepath",
                tint: look.accentText,
                enabled: !status.busy && connecting == nil,
                action: { if status.needsSignIn { connect(provider) } else { sync.now() } }
            ) {
                if status.busy || connecting == provider { ProgressView() }
            }
            if provider == .google {
                PrefDivider()
                // Google's sign-in again (it offers the account chooser), then the new account in place of this one, as a
                // first connection does; the old account's access is not withdrawn first.
                PrefRow(
                    title: L("drive_change_account"),
                    subtitle: L("drive_change_account_text"),
                    symbol: "person.2.circle",
                    tint: look.accentText,
                    enabled: !status.busy && connecting == nil,
                    action: { connect(.google) }
                ) {
                    if connecting == .google { ProgressView() } else { chevron }
                }
            }
            PrefDivider()
            PrefRow(
                title: L("drive_disconnect"),
                subtitle: L("cloud_disconnect_text", provider.name),
                symbol: "link.badge.plus",
                tint: Palette.danger,
                titleColor: Palette.danger,
                action: { sync.disconnect() }
            )
        }
    }

    /// The providers this device does not sync with: picking one connects it, in place of the current one after asking.
    private var choicePanel: some View {
        let others = CloudProvider.allCases.filter { $0 != sync.status.provider }
        return Panel {
            ForEach(Array(others.enumerated()), id: \.element) { index, provider in
                if index > 0 { PrefDivider() }
                PrefRow(
                    title: L(provider == .google ? "drive_connect" : "icloud_connect"),
                    subtitle: L(provider == .google ? "drive_connect_text" : "icloud_connect_text"),
                    symbol: provider == .google ? "icloud.and.arrow.up" : "icloud",
                    tint: look.accentText,
                    enabled: connecting == nil,
                    action: { if sync.connected { switching = provider } else { connect(provider) } }
                ) {
                    if connecting == provider { ProgressView() } else { chevron }
                }
            }
        }
    }

    /// While attachments move, the core's short words for it ("Uploading attachments… 42%") in place of "Syncing…".
    private func line(_ status: CloudSync.Status, _ progress: SyncProgressView?) -> String {
        if let progress { return progress.text }
        if status.busy { return L("drive_syncing") }
        if let error = status.error { return error }
        if status.lastSync > 0 { return L("drive_last_sync", relativeTime(status.lastSync)) }
        return L("drive_never")
    }

    /// Google shows its sign-in sheet first; iCloud uses the device's account.
    private func connect(_ provider: CloudProvider) {
        connecting = provider
        Task {
            defer { connecting = nil }
            do {
                if provider == .google { _ = try await sync.signInToGoogle() }
                if let failed = await sync.connect(provider) { Toaster.shared.show(failed) }
            } catch is CancellationError {
                // The person backed out.
            } catch {
                Toaster.shared.show(describe(error))
            }
        }
    }
}

/// A backup file to hand to the system's save sheet.
struct BackupFile: FileDocument {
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
