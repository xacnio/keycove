import SwiftUI
import KeycoveCore

/// The sync provider holds a different vault than this phone's: sync stops until the person picks one. Keeping this vault
/// deletes the other one from the provider; using the other vault opens it with its master password and Secret Key and puts
/// it in this one's place. (Android's `VaultConflictDialog`.)
struct VaultConflictSheet: View {
    @ObservedObject private var sync = CloudSync.shared
    @Environment(\.look) private var look

    private enum Step { case choose, keep, takeOver }

    @State private var step = Step.choose
    @State private var busy = false
    @State private var error: String?
    @State private var secretKey = ""
    @State private var password = ""

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                Text(title).font(.kcTitle).foregroundStyle(Palette.text)
                if let other = sync.status.conflict.first {
                    content(other)
                }
                if let error {
                    Note(text: error, color: Palette.danger)
                }
                buttons
            }
            .padding(20)
        }
        .keycoveScreen()
        .interactiveDismissDisabled()
        .onChangeCompat(of: sync.status.conflict.first?.vaultId) { _, _ in
            step = .choose
            error = nil
        }
    }

    private var title: String {
        switch step {
        case .choose: return L("conflict_title")
        case .keep: return L("conflict_keep_q")
        case .takeOver: return L("conflict_take_title")
        }
    }

    @ViewBuilder
    private func content(_ other: OtherVault) -> some View {
        switch step {
        case .choose:
            let when = remoteTime(other.modified).map { relativeTime($0) } ?? ""
            Text(L("conflict_text", Lp("conflict_devices", Int(other.devices)), when))
                .font(.kcCallout).foregroundStyle(Palette.dim)
            Text(
                L("conflict_size", KeycoveCore.sizeText(bytes: other.size)) + "\n" +
                    L(other.needsSecretKey ? "conflict_type_secret" : "conflict_type_password")
            )
            .font(.kcCaption).foregroundStyle(Palette.dim)
            Text(L("conflict_contents_hidden")).font(.kcCaption).foregroundStyle(Palette.mute)
            ChoiceRow(symbol: "checkmark.icloud", tint: Palette.success, title: L("conflict_keep"), text: L("conflict_keep_text"), enabled: !busy) {
                step = .keep
                error = nil
            }
            ChoiceRow(symbol: "icloud.and.arrow.down", tint: look.accentText, title: L("conflict_take"), text: L("conflict_take_text"), enabled: !busy) {
                step = .takeOver
                error = nil
            }
            // Another profile's vault (here or on another device) shares the account: both stay and sync on.
            ChoiceRow(symbol: "square.on.square", tint: look.accentText, title: L("sync_keep_both"), text: L("sync_keep_both_text"), enabled: !busy) {
                sync.keepBoth()
            }
            ChoiceRow(symbol: "link.badge.plus", tint: Palette.danger, title: L("conflict_stop"), text: L("conflict_stop_text"), enabled: !busy, danger: true) {
                sync.disconnect()
            }
        case .keep:
            Text(L("conflict_keep_warning")).font(.kcCallout).foregroundStyle(Palette.dim)
        case .takeOver:
            Text(L(other.needsSecretKey ? "conflict_take_warning" : "conflict_take_warning_simple"))
                .font(.kcCallout).foregroundStyle(Palette.dim)
            if other.needsSecretKey {
                KcField(label: L("secret_key"), text: $secretKey, mono: true, capitalization: .characters)
            }
            KcField(label: L("master_password"), text: $password, secret: true, contentType: .password, submitLabel: .go) {
                if !busy && !password.isEmpty { takeOver() }
            }
        }
    }

    @ViewBuilder
    private var buttons: some View {
        switch step {
        case .choose:
            EmptyView()
        case .keep:
            PrimaryButton(title: L("conflict_keep_confirm"), busy: busy, action: keep)
            QuietButton(L("back"), color: Palette.dim, action: back).disabled(busy)
        case .takeOver:
            let needsKey = sync.status.conflict.first?.needsSecretKey ?? true
            PrimaryButton(
                title: L("conflict_take_confirm"), busy: busy,
                enabled: !password.isEmpty && (!needsKey || !secretKey.trimmingCharacters(in: .whitespaces).isEmpty),
                action: takeOver
            )
            QuietButton(L("back"), color: Palette.dim, action: back).disabled(busy)
        }
    }

    private func back() {
        step = .choose
        error = nil
    }

    private func keep() {
        busy = true
        error = nil
        Task {
            let failed = await sync.keepThisVault()
            busy = false
            error = failed
        }
    }

    private func takeOver() {
        // A two-secret vault needs its key; a password-only one opens with the password alone.
        let needsKey = sync.status.conflict.first?.needsSecretKey ?? true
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
        error = nil
        let typed = Data(password.utf8)
        Task {
            let failed = await sync.useOtherVault(password: typed, secretKey: key)
            busy = false
            error = failed
            if failed == nil {
                password = ""
                secretKey = ""
                Toaster.shared.show(L("vault_replaced"))
            }
        }
    }
}

private struct ChoiceRow: View {
    let symbol: String
    let tint: Color
    let title: String
    let text: String
    let enabled: Bool
    var danger = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                Image(systemName: symbol).font(.system(size: 20)).foregroundStyle(tint).frame(width: 26)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.kcBodyMedium).foregroundStyle(danger ? Palette.danger : Palette.text)
                    Text(text).font(.kcCaption).foregroundStyle(Palette.mute).multilineTextAlignment(.leading)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.horizontal, 14).padding(.vertical, 12)
            .background(RoundedRectangle(cornerRadius: fieldRadius, style: .continuous).fill(Palette.raised))
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
    }
}

private struct VaultConflictModifier: ViewModifier {
    @ObservedObject private var sync = CloudSync.shared

    func body(content: Content) -> some View {
        content.sheet(isPresented: Binding(get: { !sync.status.conflict.isEmpty }, set: { _ in })) {
            VaultConflictSheet()
        }
    }
}

extension View {
    /// Shows the "another vault is in this account" choice over the open vault while there is one.
    func vaultConflictSheet() -> some View {
        modifier(VaultConflictModifier())
    }
}
