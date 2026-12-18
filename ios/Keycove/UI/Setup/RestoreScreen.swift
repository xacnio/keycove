import SwiftUI
import UniformTypeIdentifiers
import AuthenticationServices
import KeycoveCore

/// Bring a vault to this iPhone: from a backup file, or from the Google Drive or iCloud account the other device syncs to.
/// Opens with the master password and Secret Key of the vault being brought (Android's `RestoreScreen`). Two steps: where
/// the vault is (it moves on by itself once one is found), then its master password and Secret Key.
struct RestoreScreen: View {
    @EnvironmentObject private var session: Session
    @Environment(\.look) private var look

    @State private var file: Data?
    /// From a provider: every vault in the account, newest first (`file` is the first one's).
    @State private var vaults: [FoundVault] = []
    @State private var fileName = ""
    @State private var password = ""
    @State private var secretKey = ""
    @State private var busy = false
    @State private var error: String?
    /// The provider `vaults` came from; nil for a backup file.
    @State private var source: CloudProvider?
    /// The provider being searched, while it is.
    @State private var finding: CloudProvider?
    @State private var picking = false
    @State private var step = 1
    /// Whether the found vault is protected by a Secret Key, so we know whether to ask for one.
    @State private var needsKey = true

    private var fromFile: Bool { file != nil && source == nil }
    private var ready: Bool {
        file != nil && !password.isEmpty && (!needsKey || !secretKey.trimmingCharacters(in: .whitespaces).isEmpty)
    }

    var body: some View {
        SetupForm(title: L("restore_title")) {
            SetupSteps(current: step, total: 2)
            if step == 1 { sources } else { credentials }
        }
        .setupBack(step: $step)
        .onChangeCompat(of: password) { _, _ in error = nil }
        .onChangeCompat(of: secretKey) { _, _ in error = nil }
        .fileImporter(isPresented: $picking, allowedContentTypes: [.data], allowsMultipleSelection: false) { result in
            if case .success(let urls) = result, let url = urls.first { load(url) }
        }
    }

    /// Step 1: Google Drive, iCloud or a backup file.
    @ViewBuilder private var sources: some View {
        Text(L("restore_intro")).font(.kcCallout).foregroundStyle(Palette.onBackdropText).onBackdrop()
        ForEach(CloudProvider.allCases, id: \.self) { provider in
            sourceRow(
                symbol: provider == .google ? "icloud.and.arrow.down" : "icloud",
                title: source == provider ? fileName : L(provider == .google ? "join_drive" : "ios_join_icloud"),
                hint: source == provider ? nil : L("join_drive_hint"),
                selected: source == provider,
                busy: finding == provider
            ) {
                find(provider)
            }
        }
        sourceRow(
            symbol: "doc",
            title: fromFile ? fileName : L("choose_backup"),
            hint: fromFile ? nil : L("choose_backup_hint"),
            selected: fromFile,
            busy: false
        ) {
            picking = true
        }
        if let error {
            Note(text: error, color: Palette.danger).onBackdrop()
        }
    }

    /// Step 2: what was found (a tap goes back to choose again), then the vault's master password and Secret Key.
    @ViewBuilder private var credentials: some View {
        sourceRow(
            symbol: source == nil ? "doc" : (source == .google ? "icloud.and.arrow.down" : "icloud"),
            title: L("restore_found"),
            hint: fileName,
            selected: true,
            busy: false
        ) {
            withAnimation(.easeOut(duration: 0.2)) { step = 1 }
        }
        Text(L(needsKey ? "restore_creds_intro" : "restore_creds_intro_simple"))
            .font(.kcCallout).foregroundStyle(Palette.onBackdropText).onBackdrop()
        KcField(
            label: L("master_password"),
            text: $password,
            secret: true,
            error: needsKey ? nil : error,
            submitLabel: needsKey ? .next : .done,
            onSubmit: needsKey ? nil : restore,
            autofocus: true
        )
        if needsKey {
            KcField(
                label: L("secret_key"),
                text: $secretKey,
                mono: true,
                capitalization: .characters,
                error: error,
                submitLabel: .done,
                onSubmit: restore
            )
        }
        PrimaryButton(title: L("restore"), busy: busy, enabled: ready, action: restore)
    }

    /// Something to open was found: note its type, then on to its credentials.
    private func advance() {
        error = nil
        needsKey = file.map { KeycoveCore.backupNeedsSecretKey(backup: $0) } ?? true
        withAnimation(.easeOut(duration: 0.2)) { step = 2 }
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
                    if let hint { Text(hint).font(.kcCaption).foregroundStyle(Palette.dim) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if busy { ProgressView().tint(look.accentText) }
            }
            .padding(16)
            .glass(shape, tint: selected ? look.accent : nil)
            .overlay(shape.strokeBorder(selected ? look.accent : Color.clear, lineWidth: 1))
        }
        .buttonStyle(.plain)
        .disabled(finding != nil)
    }

    // MARK: Backup file

    private func load(_ url: URL) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        source = nil
        vaults = []
        guard let bytes = try? Data(contentsOf: url) else {
            file = nil
            error = L("ios_file_unreadable")
            return
        }
        fileName = url.lastPathComponent
        if KeycoveCore.isBackup(backup: bytes) {
            file = bytes
            advance()
        } else {
            file = nil
            error = L("not_a_backup")
        }
    }

    // MARK: Google Drive or iCloud

    /// Google shows its sign-in sheet first; iCloud uses the device's account.
    private func find(_ provider: CloudProvider) {
        guard finding == nil else { return }
        finding = provider
        Task { @MainActor in
            defer { finding = nil }
            do {
                if provider == .google { _ = try await CloudSync.shared.signInToGoogle() }
                let found = try await CloudSync.shared.findVaults(provider)
                guard let newest = found.first else {
                    error = L(provider == .google ? "drive_no_vault" : "icloud_no_vault")
                    return
                }
                vaults = found
                file = newest.snapshot
                fileName = driveDescription(found)
                source = provider
                advance()
            } catch {
                // Cancelling the sign-in sheet says nothing.
                if error is CancellationError { return }
                if let web = error as? ASWebAuthenticationSessionError, web.code == .canceledLogin { return }
                let message = describe(error)
                if !message.isEmpty { self.error = message }
            }
        }
    }

    private func driveDescription(_ found: [FoundVault]) -> String {
        guard let newest = found.first else { return "" }
        if found.count > 1 { return Lp("drive_found_many", found.count) }
        var text = Lp("drive_found", Int(newest.devices))
        if let millis = remoteTime(newest.modified) {
            let formatter = RelativeDateTimeFormatter()
            formatter.unitsStyle = .short
            let date = Date(timeIntervalSince1970: TimeInterval(millis) / 1000)
            text += " · " + formatter.localizedString(for: date, relativeTo: Date())
        }
        return text
    }

    // MARK: Opening it

    private func restore() {
        guard ready, !busy, let bytes = file else { return }
        // A two-secret vault needs its key; a password-only one is opened by the password alone.
        let key: String?
        if needsKey {
            guard let parsed = KeycoveCore.normalizeSecretKey(text: secretKey) else {
                error = L("bad_secret_key")
                return
            }
            key = parsed
        } else {
            key = nil
        }
        busy = true
        let secret = Data(password.utf8)
        let candidates = (source != nil && !vaults.isEmpty) ? vaults.map(\.snapshot) : [bytes]
        let joined = source
        Task { @MainActor in
            do {
                try await session.work {
                    // The first vault these credentials open; wrong for all of them: the last error.
                    var failure: KeycoveError?
                    for candidate in candidates {
                        do {
                            if let key {
                                try KeycoveCore.joinFromBackup(backup: candidate, password: secret, secretKey: key)
                            } else {
                                try KeycoveCore.joinFromBackupPasswordOnly(backup: candidate, password: secret)
                            }
                            failure = nil
                            break
                        } catch let wrong as KeycoveError where wrong.isWrongCredentials {
                            failure = wrong
                        }
                    }
                    if let failure { throw failure }
                }
                if let key { Keys.saveSecretKey(key) }
                if let joined { CloudSync.shared.joined(joined) }
                Session.shared.refresh()
            } catch {
                self.error = describe(error)
                busy = false
            }
        }
    }
}
