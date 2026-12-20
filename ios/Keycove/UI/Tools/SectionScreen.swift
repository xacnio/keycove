import SwiftUI
import KeycoveCore

/// A choice of the section's lock (`SectionLock.choices`, from the core) in words.
private func sectionLockLabel(_ minutes: Int) -> String {
    switch minutes {
    case 0: return L("tools_section_lock_with_vault")
    case 1: return L("tools_section_lock_1")
    case 5: return L("tools_section_lock_5")
    case 15: return L("tools_section_lock_15")
    case 60: return L("tools_section_lock_60")
    default: return L("lock_minutes", minutes)
    }
}

/// A result or an error under the form, and whether it is good news.
private struct SectionMessage: Equatable {
    let text: String
    let good: Bool
}

/// The protected section: unlock it, lock it, set it up, change or remove its password.
@MainActor
struct SectionScreen: View {
    @EnvironmentObject private var session: Session
    @EnvironmentObject private var router: Router
    @ObservedObject private var lock = SectionLock.shared
    @Environment(\.look) private var look

    /// `off`, `locked`, `open`; nil while it is read.
    @State private var state: String?
    @State private var hidden = 0
    @State private var refreshes = 0
    @State private var busy = false
    @State private var message: SectionMessage?
    @State private var canBiometric = false
    @State private var prompted = false
    @State private var confirmRemove = false
    @State private var minutes = SectionLock.shared.minutes
    @State private var biometric = SectionKeys.wanted
    /// The Secret Key kept on this device, or the one typed when there is none.
    @State private var savedKey = Keys.secretKey()
    @State private var typedKey = ""
    private let technical: [String: String]

    init() {
        var names: [String: String] = [:]
        for info in KeycoveCore.kinds() where info.technical { names[info.kind] = info.name }
        technical = names
    }

    private var needsKey: Bool { savedKey == nil }

    /// The Secret Key to unlock with: the stored one, or the typed one when it is a valid key.
    private func resolveKey() -> String? {
        if let savedKey { return savedKey }
        if let normalized = KeycoveCore.normalizeSecretKey(text: typedKey) { return normalized }
        message = SectionMessage(text: L("bad_secret_key"), good: false)
        return nil
    }

    private func loadState() {
        state = try? KeycoveCore.sectionState()
        hidden = Int((try? KeycoveCore.lockedCount()) ?? 0)
        canBiometric = state == "locked" && Biometry.available && SectionKeys.ready(KeycoveCore.vaultId())
    }

    // MARK: Actions

    private func opened() async {
        // Biometric unlock stays on the password if this fails; the next unlock tries again.
        _ = try? await session.work { try SectionKeys.arm() }
        lock.touch()
        session.reload(quiet: true)
        message = nil
        Toaster.shared.show(L("tools_section_unlocked_toast"))
        refreshes += 1
    }

    private func unlockWithPassword(_ password: String, done: @escaping () -> Void) {
        guard !busy, let key = resolveKey() else { return }
        busy = true
        message = nil
        Task {
            defer { busy = false }
            do {
                try await session.work { try KeycoveCore.unlockSection(password: Data(password.utf8), secretKeyText: key) }
                done()
                await opened()
            } catch {
                message = SectionMessage(text: describe(error), good: false)
            }
        }
    }

    private func unlockWithBiometric() async {
        guard !busy else { return }
        busy = true
        message = nil
        defer {
            busy = false
            refreshes += 1
        }
        do {
            let reason = L("tools_section_fingerprint_prompt")
            let key = try await Task.detached(priority: .userInitiated) { try SectionKeys.open(reason: reason) }.value
            try await session.work { try KeycoveCore.unlockSectionWithKey(key: key) }
            await opened()
        } catch BiometricFailure.cancelled {
            // The person went on with the password.
        } catch BiometricFailure.lockedOut {
            message = SectionMessage(text: L("tools_section_fingerprint_lockout"), good: false)
        } catch BiometricFailure.changed {
            message = SectionMessage(text: L("tools_section_fingerprint_changed"), good: false)
        } catch BiometricFailure.other(let text) {
            message = SectionMessage(text: text, good: false)
        } catch let failed as KeycoveError {
            // A stale key: ask for the password and seal a new one.
            SectionKeys.clear()
            message = SectionMessage(text: failed.text, good: false)
        } catch {
            SectionKeys.clear()
            message = SectionMessage(text: L("tools_section_fingerprint_changed"), good: false)
        }
    }

    private func create(_ password: String, _ confirm: String, done: @escaping () -> Void) {
        guard !busy, let key = resolveKey() else { return }
        busy = true
        message = nil
        Task {
            defer { busy = false }
            do {
                let moved = try await session.work {
                    try Int(KeycoveCore.createSection(password: Data(password.utf8), confirm: Data(confirm.utf8), secretKeyText: key))
                }
                done()
                lock.touch()
                session.reload()
                let text = Lp("tools_section_created", moved)
                message = SectionMessage(text: text, good: true)
                Toaster.shared.show(text)
                refreshes += 1
            } catch {
                message = SectionMessage(text: describe(error), good: false)
            }
        }
    }

    private func change(_ password: String, _ confirm: String, done: @escaping () -> Void) {
        lock.touch()
        guard !busy, let key = resolveKey() else { return }
        busy = true
        message = nil
        Task {
            defer { busy = false }
            do {
                try await session.work {
                    try KeycoveCore.changeSectionPassword(password: Data(password.utf8), confirm: Data(confirm.utf8), secretKeyText: key)
                    // The old sealed key is forgotten; a fresh one if biometric unlock is on.
                    SectionKeys.clear()
                    _ = try? SectionKeys.arm()
                }
                done()
                session.reload()
                message = SectionMessage(text: L("tools_section_changed"), good: true)
            } catch {
                message = SectionMessage(text: describe(error), good: false)
            }
        }
    }

    private func remove() {
        busy = true
        message = nil
        Task {
            defer { busy = false }
            do {
                let moved = try await session.work { try Int(KeycoveCore.removeSection()) }
                SectionKeys.wanted = false
                biometric = false
                session.reload()
                let text = Lp("tools_section_removed", moved)
                message = SectionMessage(text: text, good: true)
                Toaster.shared.show(text)
                refreshes += 1
            } catch {
                message = SectionMessage(text: describe(error), good: false)
            }
        }
    }

    private func setBiometric(_ on: Bool) {
        lock.touch()
        biometric = on
        if on {
            SectionKeys.wanted = true
            Task {
                do {
                    try await session.work { try SectionKeys.arm() }
                    message = SectionMessage(text: L("tools_section_fingerprint_on"), good: true)
                } catch {
                    SectionKeys.wanted = false
                    biometric = false
                    message = SectionMessage(text: L("tools_section_fingerprint_failed"), good: false)
                }
                refreshes += 1
            }
        } else {
            SectionKeys.wanted = false
            message = SectionMessage(text: L("tools_section_fingerprint_off"), good: true)
            refreshes += 1
        }
    }

    // MARK: Body

    var body: some View {
        ToolsForm(L("tools_section_title")) {
            switch state {
            case "off":
                offContent
            case "locked":
                lockedContent
            case "open":
                openContent
            default:
                ProgressView().tint(look.accent).frame(maxWidth: .infinity).padding(.top, 60)
            }
        }
        .task(id: [session.all.count, lock.changes, refreshes]) { loadState() }
        // Being here counts as using the section: its lock timer starts again.
        .onChangeCompat(of: state) { _, now in if now == "open" { lock.touch() } }
        // Like the vault's lock screen: ask for Face ID at once, the first time.
        .task(id: canBiometric) {
            if canBiometric && !prompted {
                prompted = true
                await unlockWithBiometric()
            }
        }
        .alert(L("tools_section_remove_title"), isPresented: $confirmRemove) {
            Button(L("cancel"), role: .cancel) {}
            Button(L("tools_section_remove"), role: .destructive) { remove() }
        } message: {
            Text(Lp("tools_section_remove_text", openItems.count))
        }
    }

    private var openItems: [Item] {
        session.all.filter { technical[$0.kind] != nil && !$0.trashed }
    }

    /// The Secret Key field, only when this device has none stored.
    @ViewBuilder private var keyField: some View {
        if needsKey {
            KcField(label: L("ios_tools_secret_key"), text: $typedKey, mono: true, capitalization: .characters)
            Note(text: L("ios_tools_secret_key_hint"), color: Palette.mute)
        }
    }

    @ViewBuilder private var messageNote: some View {
        if let message { Banner(text: message.text, color: message.good ? Palette.success : Palette.danger) }
    }

    // MARK: Off

    @ViewBuilder private var offContent: some View {
        ToolsHero(symbol: "shield", tint: look.accentText, title: L("tools_section_off_title"), text: L("tools_section_off_text"))
        Banner(text: L("tools_section_forget_warning"), color: Palette.warn, symbol: "exclamationmark.shield")
        keyField
        PasswordPair(busy: busy, button: L("tools_section_create"), busyButton: L("tools_section_creating"),
                     onSubmit: create, onError: { message = SectionMessage(text: $0, good: false) })
        messageNote
    }

    // MARK: Locked

    @ViewBuilder private var lockedContent: some View {
        ToolsHero(symbol: "lock", tint: look.accentText, title: L("tools_section_locked_title"),
                  text: Lp("tools_section_locked_text", hidden))
        UnlockForm(
            busy: busy,
            error: message.flatMap { $0.good ? nil : $0.text },
            canBiometric: canBiometric,
            onUnlock: unlockWithPassword,
            onBiometric: { Task { await unlockWithBiometric() } },
            onTyping: { message = nil },
            extra: { keyField }
        )
    }

    // MARK: Open

    @ViewBuilder private var openContent: some View {
        let items = openItems
        Panel {
            HStack(spacing: 12) {
                Image(systemName: "lock.open")
                    .font(.system(size: 20)).foregroundStyle(Palette.success)
                    .frame(width: 40, height: 40)
                    .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Palette.success.opacity(0.14)))
                VStack(alignment: .leading, spacing: 2) {
                    Text(L("tools_section_open_title")).font(.kcHeadline)
                    Text(L("tools_section_open_text")).font(.kcCaption).foregroundStyle(Palette.mute)
                }
                Spacer(minLength: 0)
            }
            .padding(16)
            ToolsSecondaryButton(title: L("tools_section_lock_now"), symbol: "lock", enabled: !busy) {
                message = nil
                lock.lockNow()
                Toaster.shared.show(L("tools_section_locked_toast"))
            }
            .padding(.horizontal, 16).padding(.bottom, 16)
        }
        messageNote

        SectionLabel(Lp("tools_section_items", items.count))
        Panel {
            if items.isEmpty {
                Text(L("tools_section_empty"))
                    .font(.kcCallout).foregroundStyle(Palette.mute).multilineTextAlignment(.center)
                    .frame(maxWidth: .infinity).padding(20)
            } else {
                ForEach(Array(items.enumerated()), id: \.offset) { index, item in
                    if index > 0 { ToolsRule() }
                    SectionItemRow(item: item, kind: technical[item.kind] ?? "") {
                        lock.touch()
                        router.push(.detail(item.id))
                    }
                }
            }
        }

        SectionLabel(L("tools_section_settings"))
        Panel {
            VStack(alignment: .leading, spacing: 10) {
                Text(L("tools_section_autolock")).font(.kcBody)
                Text(L("tools_section_autolock_hint")).font(.kcCaption).foregroundStyle(Palette.mute)
                ToolsFlow(spacing: 6) {
                    ForEach(SectionLock.choices, id: \.self) { value in
                        ToolsChoice(text: sectionLockLabel(value), selected: minutes == value) {
                            minutes = value
                            lock.minutes = value
                        }
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(16)
            if Biometry.available {
                ToolsRule()
                ToolsSwitchRow(title: L("tools_section_fingerprint"), isOn: biometric,
                               hint: L("tools_section_fingerprint_hint"), enabled: !busy) { on in setBiometric(on) }
            }
        }

        SectionLabel(L("tools_section_change_title"))
        keyField
        PasswordPair(busy: busy, button: L("tools_section_change"), busyButton: L("tools_section_saving"),
                     onSubmit: change, onError: { message = SectionMessage(text: $0, good: false) })

        ToolsSecondaryButton(title: L("tools_section_remove"), symbol: "trash", color: Palette.danger, enabled: !busy) {
            confirmRemove = true
        }
        .padding(.top, 4)
    }
}

/// The new password and its confirmation, for making the section or changing its password.
private struct PasswordPair: View {
    let busy: Bool
    let button: String
    let busyButton: String
    let onSubmit: (String, String, @escaping () -> Void) -> Void
    let onError: (String) -> Void

    @State private var password = ""
    @State private var confirm = ""

    /// The core's rules for a new section password (at least 8 characters, the same twice), in its words. That it
    /// differs from the master password is checked when the section is made or changed.
    private var problem: String? {
        KeycoveCore.checkNewSectionPassword(password: Data(password.utf8), confirm: Data(confirm.utf8))?.message
    }

    private func submit() {
        guard !busy else { return }
        if let problem {
            onError(problem)
        } else {
            onSubmit(password, confirm) {
                password = ""
                confirm = ""
            }
        }
    }

    var body: some View {
        VStack(spacing: 10) {
            KcField(label: L("tools_section_new_password"), text: $password, secret: true)
            KcField(
                label: L("tools_section_confirm_password"), text: $confirm, secret: true,
                error: !confirm.isEmpty && confirm != password && confirm.count >= password.count ? L("tools_section_mismatch") : nil,
                submitLabel: .done, onSubmit: submit
            )
            PrimaryButton(title: busy ? busyButton : button, busy: busy, enabled: !password.isEmpty && !confirm.isEmpty, action: submit)
        }
    }
}

/// The password field and buttons of the locked state.
private struct UnlockForm<Extra: View>: View {
    let busy: Bool
    let error: String?
    let canBiometric: Bool
    let onUnlock: (String, @escaping () -> Void) -> Void
    let onBiometric: () -> Void
    let onTyping: () -> Void
    @ViewBuilder let extra: () -> Extra

    @State private var password = ""

    private func submit() {
        if !password.isEmpty { onUnlock(password) { password = "" } }
    }

    var body: some View {
        VStack(spacing: 14) {
            extra()
            KcField(
                label: L("tools_section_password"),
                text: Binding(get: { password }, set: { password = $0; onTyping() }),
                secret: true, error: error, submitLabel: .go, onSubmit: submit
            )
            PrimaryButton(
                title: L(busy ? "tools_section_unlocking" : "tools_section_unlock"),
                busy: busy, enabled: !password.isEmpty, action: submit
            )
            if canBiometric {
                ToolsSecondaryButton(title: L("tools_section_unlock_fingerprint"), symbol: Biometry.symbol, enabled: !busy, action: onBiometric)
            }
        }
    }
}

private struct SectionItemRow: View {
    let item: Item
    let kind: String
    let action: () -> Void

    var body: some View {
        let second = [kind, item.subtitle].filter { !$0.trimmingCharacters(in: .whitespaces).isEmpty }.joined(separator: " · ")
        Button(action: action) {
            HStack(spacing: 12) {
                ItemTile(item: item, size: 38)
                VStack(alignment: .leading, spacing: 0) {
                    Text(item.title.isEmpty ? L("untitled") : item.title)
                        .font(.kcBodyMedium).foregroundStyle(Palette.text).lineLimit(1)
                    if !second.isEmpty {
                        Text(second).font(.kcCaption).foregroundStyle(Palette.mute).lineLimit(1)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Image(systemName: "chevron.right").font(.system(size: 14, weight: .semibold)).foregroundStyle(Palette.mute)
            }
            .padding(.horizontal, 14).padding(.vertical, 12)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}
