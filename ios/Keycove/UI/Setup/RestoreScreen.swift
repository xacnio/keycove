// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import UniformTypeIdentifiers
import AuthenticationServices
import KeycoveCore

/// Two steps: find the vault (advances once found), then its master password and Secret Key.
struct RestoreScreen: View {
    @EnvironmentObject private var session: Session
    @Environment(\.look) private var look

    @State private var file: Data?
    /// From a provider: every vault in the account, newest first.
    @State private var vaults: [FoundVault] = []
    @State private var fileName = ""
    @State private var password = ""
    @State private var secretKey = ""
    @State private var busy = false
    @State private var error: String?
    /// Nil for a backup file.
    @State private var source: CloudProvider?
    @State private var finding: CloudProvider?
    @State private var picking = false
    @State private var step = 1
    @State private var fileNeedsKey = true
    /// Picked vault id, tried first. Defaults to the newest.
    @State private var chosen: String?

    private var fromFile: Bool { file != nil && source == nil }
    private var fromAccount: Bool { source != nil && !vaults.isEmpty }
    private var choosing: Bool { fromAccount && vaults.count > 1 }
    private var chosenVault: FoundVault? { vaults.first { $0.vaultId == chosen } ?? vaults.first }

    /// Picked vault first, then the account's others, so a wrong pick still opens the right one.
    private var candidates: [RestoreCandidate] {
        guard fromAccount else {
            return file.map { [RestoreCandidate(snapshot: $0, needsKey: fileNeedsKey)] } ?? []
        }
        let first = chosenVault?.vaultId
        let ordered = vaults.filter { $0.vaultId == first } + vaults.filter { $0.vaultId != first }
        return ordered.map { RestoreCandidate(snapshot: $0.snapshot, needsKey: $0.needsSecretKey) }
    }

    private var needsKey: Bool {
        fromAccount ? (chosenVault?.needsSecretKey ?? true) : fileNeedsKey
    }

    /// Key may stay empty if some vault is password-only; key-protected ones are then skipped.
    private var keyRequired: Bool {
        needsKey && candidates.allSatisfy { $0.needsKey }
    }

    private var ready: Bool {
        file != nil && !password.isEmpty && (!keyRequired || !secretKey.trimmingCharacters(in: .whitespaces).isEmpty)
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
        if choosing { picker }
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

    private func advance() {
        error = nil
        fileNeedsKey = file.map { KeycoveCore.backupNeedsSecretKey(backup: $0) } ?? true
        chosen = vaults.first?.vaultId
        withAnimation(.easeOut(duration: 0.2)) { step = 2 }
    }

    // MARK: Which vault

    @ViewBuilder private var picker: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(L("join_pick_title")).font(.kcHeadline).foregroundStyle(Palette.onBackdropText)
            Text(L("join_pick_text")).font(.kcCaption).foregroundStyle(Palette.onBackdropText)
        }
        .onBackdrop()
        ForEach(vaults, id: \.vaultId) { vault in
            vaultRow(vault)
        }
    }

    private func vaultRow(_ vault: FoundVault) -> some View {
        let selected = vault.vaultId == chosenVault?.vaultId
        let shape = RoundedRectangle(cornerRadius: fieldRadius, style: .continuous)
        return Button {
            error = nil
            withAnimation(.easeOut(duration: 0.15)) { chosen = vault.vaultId }
        } label: {
            HStack(spacing: 12) {
                Group {
                    if let color = vault.color {
                        ProfileDot(color: color, size: 12)
                    } else {
                        // Older devices left no label, so no colour.
                        Circle().strokeBorder(Palette.mute, lineWidth: 1).frame(width: 12, height: 12)
                    }
                }
                .frame(width: 20)
                VStack(alignment: .leading, spacing: 2) {
                    Text(vault.label ?? L("join_unnamed_vault"))
                        .font(.geist(15, .medium))
                        .foregroundStyle(vault.label == nil ? Palette.dim : Palette.text)
                        .lineLimit(1)
                    Text(vaultDetail(vault)).font(.kcCaption).foregroundStyle(Palette.dim)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if vault.needsSecretKey {
                    Text(L("secret_key"))
                        .font(.kcLabel)
                        .foregroundStyle(Palette.dim)
                        .lineLimit(1)
                        .padding(.horizontal, 8).padding(.vertical, 3)
                        .background(Capsule().fill(Palette.dim.opacity(0.14)))
                }
                Image(systemName: selected ? "checkmark.circle.fill" : "circle")
                    .font(.system(size: 18))
                    .foregroundStyle(selected ? look.accentText : Palette.mute)
            }
            .padding(14)
            .glass(shape, tint: selected ? look.accent : nil)
            .overlay(shape.strokeBorder(selected ? look.accent : Color.clear, lineWidth: 1))
        }
        .buttonStyle(.plain)
        .disabled(busy)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    /// "synced 2 hours ago · 3 devices".
    private func vaultDetail(_ vault: FoundVault) -> String {
        let devices = Int(vault.devices)
        guard let millis = remoteTime(vault.modified) else { return Lp("drive_found", devices) }
        let formatter = RelativeDateTimeFormatter()
        formatter.unitsStyle = .full
        // Clamp: a clock slightly ahead of the provider's would say "in 2 seconds".
        let date = min(Date(timeIntervalSince1970: TimeInterval(millis) / 1000), Date())
        let when = formatter.localizedString(for: date, relativeTo: Date())
        return Lp("join_vault_detail", count: devices, when, devices)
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
                // Skip vaults another local profile already syncs.
                let taken = Set(ProfileList.siblingVaults().map { $0.lowercased() })
                let found = try await CloudSync.shared.findVaults(provider).filter { !taken.contains($0.vaultId.lowercased()) }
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
        guard ready, !busy, file != nil else { return }
        // Empty key field (allowed while some vault takes none): only password-only vaults are tried.
        let typed = secretKey.trimmingCharacters(in: .whitespaces)
        let key: String?
        if needsKey && !typed.isEmpty {
            guard let parsed = KeycoveCore.normalizeSecretKey(text: secretKey) else {
                error = L("bad_secret_key")
                return
            }
            key = parsed
        } else {
            key = nil
        }
        let tries = candidates.filter { !$0.needsKey || key != nil }
        guard !tries.isEmpty else {
            error = L("bad_secret_key")
            return
        }
        busy = true
        let secret = Data(password.utf8)
        let joined = source
        let mark = session.closings
        Task { @MainActor in
            do {
                // Whether the opened vault used the key, so it is kept.
                let usedKey = try await session.work { () throws -> Bool in
                    // First vault these credentials open; else the last error.
                    var failure: KeycoveError?
                    for candidate in tries {
                        do {
                            if candidate.needsKey, let key {
                                try KeycoveCore.joinFromBackup(backup: candidate.snapshot, password: secret, secretKey: key)
                                return true
                            }
                            try KeycoveCore.joinFromBackupPasswordOnly(backup: candidate.snapshot, password: secret)
                            return false
                        } catch let wrong as KeycoveError where wrong.isWrongCredentials {
                            failure = wrong
                        }
                    }
                    // `tries` is never empty: some failure was kept.
                    throw failure ?? KeycoveError.WrongCredentials(message: L("wrong_master_password"))
                }
                if usedKey, let key { Keys.saveSecretKey(key) }
                _ = Biometric.passwordGiven(fresh: true)
                if let joined { CloudSync.shared.joined(joined) }
                // First vault on this device: show the "get ready" screen once open.
                Onboarding.shared.vaultSetUp()
                let newest = KeycoveCore.lastChangeAt()
                if session.opened(since: mark), let newest {
                    session.restoredNewest = Date(timeIntervalSince1970: Double(newest) / 1000)
                }
            } catch {
                self.error = describe(error)
                busy = false
            }
        }
    }
}

private struct RestoreCandidate {
    let snapshot: Data
    let needsKey: Bool
}
