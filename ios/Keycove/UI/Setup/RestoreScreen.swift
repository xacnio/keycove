import SwiftUI
import UniformTypeIdentifiers
import AuthenticationServices
import KeycoveCore

/// Bring a vault to this iPhone: from a backup file, or from the Google Drive account the other device syncs to.
/// Opens with the master password and Secret Key of the vault being brought (Android's `RestoreScreen`).
struct RestoreScreen: View {
    @EnvironmentObject private var session: Session
    @Environment(\.look) private var look

    @State private var file: Data?
    /// From Drive: every vault in the account, newest first (`file` is the first one's).
    @State private var vaults: [CloudSync.Found] = []
    @State private var fileName = ""
    @State private var password = ""
    @State private var secretKey = ""
    @State private var busy = false
    @State private var error: String?
    @State private var driveToken: String?
    @State private var finding = false
    @State private var picking = false

    private var fromDrive: Bool { driveToken != nil }
    private var fromFile: Bool { file != nil && driveToken == nil }
    private var ready: Bool { file != nil && !password.isEmpty && !secretKey.trimmingCharacters(in: .whitespaces).isEmpty }

    var body: some View {
        SetupForm(title: L("restore_title")) {
            Text(L("restore_intro")).font(.kcCallout).foregroundStyle(Palette.dim)
            sourceRow(
                symbol: "icloud.and.arrow.down",
                title: fromDrive ? fileName : L("join_drive"),
                hint: fromDrive ? nil : L("join_drive_hint"),
                selected: fromDrive,
                busy: finding,
                action: signInToDrive
            )
            sourceRow(
                symbol: "doc",
                title: fromFile ? fileName : L("choose_backup"),
                hint: fromFile ? nil : L("choose_backup_hint"),
                selected: fromFile,
                busy: false
            ) {
                picking = true
            }
            KcField(label: L("master_password"), text: $password, secret: true)
            KcField(
                label: L("secret_key"),
                text: $secretKey,
                mono: true,
                capitalization: .characters,
                error: error,
                submitLabel: .done,
                onSubmit: restore
            )
            PrimaryButton(title: L("restore"), busy: busy, enabled: ready, action: restore)
        }
        .onChange(of: password) { _, _ in error = nil }
        .onChange(of: secretKey) { _, _ in error = nil }
        .fileImporter(isPresented: $picking, allowedContentTypes: [.data], allowsMultipleSelection: false) { result in
            if case .success(let urls) = result, let url = urls.first { load(url) }
        }
    }

    private func sourceRow(
        symbol: String, title: String, hint: String?, selected: Bool, busy: Bool, action: @escaping () -> Void
    ) -> some View {
        let shape = RoundedRectangle(cornerRadius: fieldRadius, style: .continuous)
        return Button(action: action) {
            HStack(spacing: 12) {
                Image(systemName: symbol)
                    .font(.system(size: 20))
                    .foregroundStyle(selected ? look.accentText : Palette.dim)
                    .frame(width: 28)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.geist(15, .medium)).foregroundStyle(Palette.text).lineLimit(2)
                    if let hint { Text(hint).font(.kcCaption).foregroundStyle(Palette.mute) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if busy { ProgressView().tint(look.accentText) }
            }
            .padding(16)
            .background(shape.fill(Palette.field))
            .overlay(shape.stroke(selected ? look.accent : Palette.line, lineWidth: 1))
        }
        .buttonStyle(.plain)
        .disabled(finding)
    }

    // MARK: Backup file

    private func load(_ url: URL) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        driveToken = nil
        vaults = []
        guard let bytes = try? Data(contentsOf: url) else {
            file = nil
            error = L("ios_file_unreadable")
            return
        }
        fileName = url.lastPathComponent
        if KeycoveCore.isBackup(backup: bytes) {
            file = bytes
            error = nil
        } else {
            file = nil
            error = L("not_a_backup")
        }
    }

    // MARK: Google Drive

    private func signInToDrive() {
        guard !finding else { return }
        finding = true
        Task { @MainActor in
            defer { finding = false }
            do {
                let token = try await CloudSync.shared.signIn()
                let found = try await CloudSync.shared.findVaults(token: token)
                guard let newest = found.first else {
                    error = L("drive_no_vault")
                    return
                }
                vaults = found
                file = newest.snapshot
                fileName = driveDescription(found)
                driveToken = token
                error = nil
            } catch {
                // Cancelling the sign-in sheet says nothing.
                if error is CancellationError { return }
                if let web = error as? ASWebAuthenticationSessionError, web.code == .canceledLogin { return }
                let message = describe(error)
                if !message.isEmpty { self.error = message }
            }
        }
    }

    private func driveDescription(_ found: [CloudSync.Found]) -> String {
        guard let newest = found.first else { return "" }
        if found.count > 1 { return Lp("drive_found_many", found.count) }
        var text = Lp("drive_found", newest.devices)
        if let date = Self.date(newest.modified) {
            let formatter = RelativeDateTimeFormatter()
            formatter.unitsStyle = .short
            text += " · " + formatter.localizedString(for: date, relativeTo: Date())
        }
        return text
    }

    private static func date(_ iso: String) -> Date? {
        let withFraction = ISO8601DateFormatter()
        withFraction.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let date = withFraction.date(from: iso) { return date }
        return ISO8601DateFormatter().date(from: iso)
    }

    // MARK: Opening it

    private func restore() {
        guard ready, !busy, let bytes = file else { return }
        guard let key = KeycoveCore.normalizeSecretKey(text: secretKey) else {
            error = L("bad_secret_key")
            return
        }
        busy = true
        let secret = Data(password.utf8)
        let candidates = (driveToken != nil && !vaults.isEmpty) ? vaults.map(\.snapshot) : [bytes]
        let token = driveToken
        Task { @MainActor in
            do {
                try await session.work {
                    // The first vault these credentials open; wrong for all of them: the last error.
                    var failure: KeycoveError?
                    for candidate in candidates {
                        do {
                            try KeycoveCore.joinFromBackup(backup: candidate, password: secret, secretKey: key)
                            failure = nil
                            break
                        } catch let wrong as KeycoveError where wrong.isWrongCredentials {
                            failure = wrong
                        }
                    }
                    if let failure { throw failure }
                }
                Keys.saveSecretKey(key)
                if let token { CloudSync.shared.joined(token: token) }
                Session.shared.refresh()
            } catch {
                self.error = describe(error)
                busy = false
            }
        }
    }
}
