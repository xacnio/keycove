import SwiftUI
import KeycoveCore

// The settings pages other than Sync and backup (fork D's `SyncSettingsPage`) and Appearance (`AppearanceSettings.swift`).

// MARK: - AutoFill

/// iPhone's AutoFill is a switch in the Settings app, not something an app can turn on: this says whether it is on and where to
/// go. (Android's `AutofillPage`, which also offers the floating button; iOS has none.)
struct AutofillSettingsPage: View {
    @State private var enabled: Bool?
    @State private var offerSave = Shared.defaults.object(forKey: "autofill_save_enabled") as? Bool ?? true
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.look) private var look

    var body: some View {
        PrefPage(title: L("settings_autofill")) {
            PrefIntro(L("ios_autofill_intro"))

            PrefGroup(L("autofill_service")) {
                PrefRow(
                    title: L("autofill_service"),
                    subtitle: L(enabled == true ? "ios_autofill_status_on" : "ios_autofill_status_off"),
                    symbol: enabled == true ? "checkmark.circle" : "exclamationmark.circle",
                    tint: enabled == true ? Palette.success : Palette.warn
                )
            }

            if enabled != true {
                PrefGroup(L("ios_autofill_steps_title"), note: L("ios_autofill_note")) {
                    step(1, "ios_autofill_step_1")
                    PrefDivider()
                    step(2, "ios_autofill_step_2")
                    PrefDivider()
                    step(3, "ios_autofill_step_3")
                }
            } else {
                PrefFootnote(L("ios_autofill_note"))
            }

            // iOS 26.2+: the system offers Keycove new passwords; the extension reads this switch (SavePasswordSupport.defaultsKey).
            PrefGroup(L("ios_autofill_save_title"), note: L("ios_autofill_save_note")) {
                PrefSwitchRow(
                    title: L("ios_autofill_save_offer"),
                    subtitle: L("ios_autofill_save_offer_text"),
                    symbol: "square.and.arrow.down",
                    tint: PrefHue.security,
                    isOn: Binding(
                        get: { offerSave },
                        set: {
                            offerSave = $0
                            Shared.defaults.set($0, forKey: "autofill_save_enabled")
                        }
                    )
                )
            }

            PrimaryButton(title: L("ios_open_settings")) {
                guard let url = URL(string: UIApplication.openSettingsURLString) else { return }
                UIApplication.shared.open(url)
            }
        }
        .task { enabled = await prefAutofillEnabled() }
        .onChangeCompat(of: scenePhase) { _, phase in
            if phase == .active { Task { enabled = await prefAutofillEnabled() } }
        }
    }

    private func step(_ number: Int, _ key: String) -> some View {
        HStack(alignment: .top, spacing: 14) {
            Text("\(number)")
                .font(.geistMono(13))
                .foregroundStyle(look.accentText)
                .frame(width: 28, height: 28)
                .background(Circle().fill(look.accent.opacity(0.16)))
            Text(L(key)).font(PrefFont.title).foregroundStyle(Palette.dim).frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 16).padding(.vertical, 12)
    }
}

// MARK: - Security

/// When Keycove locks itself, whether Face ID opens it, the Secret Key, the protected section. (Android's `SecurityPage`.)
struct SecuritySettingsPage: View {
    @EnvironmentObject private var session: Session
    @EnvironmentObject private var router: Router
    @ObservedObject private var places = HomePlaces.shared
    @State private var choosingLock = false
    @State private var choosingLeave = false
    @State private var showingKey = false
    @State private var changingPassword = false
    @State private var biometricOn = Biometric.enabled
    @Environment(\.look) private var look

    private static let lockOptions = [1, 5, 15, 60, 0]

    var body: some View {
        PrefPage(title: L("section_security")) {
            PrefIntro(L("settings_security_intro"))

            PrefGroup(L("settings_locking")) {
                PrefRow(
                    title: L("settings_auto_lock"),
                    detail: lockLabel(session.lockMinutes),
                    detailColor: look.accentText,
                    symbol: "timer",
                    tint: PrefHue.security,
                    action: { choosingLock = true }
                ) {
                    PrefChevron()
                }
                PrefDivider()
                PrefRow(
                    title: L("ios_lock_on_leave"),
                    subtitle: L("ios_lock_on_leave_text"),
                    detail: leaveLabel(session.lockOnLeaveSeconds),
                    detailColor: look.accentText,
                    symbol: "rectangle.portrait.and.arrow.right",
                    tint: PrefHue.security,
                    action: { choosingLeave = true }
                ) {
                    PrefChevron()
                }
            }

            PrefGroup(L("settings_unlocking"), note: L("settings_master_note")) {
                if Biometry.available {
                    PrefSwitchRow(
                        title: L("settings_fingerprint"),
                        subtitle: L(biometricOn ? "settings_fingerprint_on_text" : "settings_fingerprint_switched_off_text"),
                        symbol: Biometry.symbol,
                        tint: Palette.success,
                        isOn: Binding(
                            get: { biometricOn },
                            set: { on in
                                Biometric.enabled = on
                                biometricOn = on
                            }
                        )
                    )
                } else {
                    PrefRow(
                        title: L("settings_fingerprint"),
                        subtitle: L("settings_fingerprint_off_text"),
                        symbol: Biometry.symbol,
                        tint: Palette.mute,
                        action: nil
                    ) { EmptyView() }
                }
                PrefDivider()
                PrefRow(
                    title: L("show_secret_key"),
                    subtitle: L("show_secret_key_text"),
                    symbol: "key",
                    tint: PrefHue.security,
                    action: { showingKey = true }
                ) {
                    PrefChevron()
                }
                PrefDivider()
                PrefRow(
                    title: L("change_master_password"),
                    subtitle: L("change_master_password_text"),
                    symbol: "key.horizontal",
                    tint: PrefHue.security,
                    action: { changingPassword = true }
                ) {
                    PrefChevron()
                }
            }

            if places.section.state != "off" {
                PrefGroup(L("home_protected_section")) {
                    PrefRow(
                        title: L("home_protected_section"),
                        subtitle: sectionText(places.section),
                        symbol: places.section.state == "locked" ? "lock" : "lock.open",
                        tint: PrefHue.security,
                        action: { router.push(.section) }
                    ) {
                        PrefChevron()
                    }
                }
            }
        }
        .onAppear { places.refresh() }
        .confirmationDialog(L("settings_auto_lock"), isPresented: $choosingLock, titleVisibility: .visible) {
            ForEach(Self.lockOptions, id: \.self) { minutes in
                Button(lockLabel(minutes) + (minutes == session.lockMinutes ? "  ✓" : "")) { session.lockMinutes = minutes }
            }
            Button(L("cancel"), role: .cancel) {}
        }
        .confirmationDialog(L("ios_lock_on_leave"), isPresented: $choosingLeave, titleVisibility: .visible) {
            ForEach(Session.leaveOptions, id: \.self) { seconds in
                Button(leaveLabel(seconds) + (seconds == session.lockOnLeaveSeconds ? "  ✓" : "")) {
                    session.lockOnLeaveSeconds = seconds
                }
            }
            Button(L("cancel"), role: .cancel) {}
        }
        .sheet(isPresented: $showingKey) { SecretKeySheet() }
        .sheet(isPresented: $changingPassword) { ChangePasswordSheet() }
    }

    private func leaveLabel(_ seconds: Int) -> String {
        switch seconds {
        case 0: return L("ios_lock_leave_now")
        case Session.neverOnLeave: return L("ios_lock_leave_never")
        case 60: return L("ios_lock_leave_minute")
        case let s where s < 60: return L("ios_lock_leave_seconds", s)
        default: return L("ios_lock_leave_minutes", seconds / 60)
        }
    }

    private func lockLabel(_ minutes: Int) -> String {
        switch minutes {
        case 0: return L("lock_never")
        case 60: return L("lock_hour")
        default: return L("lock_minutes", minutes)
        }
    }
}

func sectionText(_ section: HomeSectionInfo) -> String {
    switch section.state {
    case "locked": return Lp("home_section_locked_text", section.lockedCount)
    case "open": return L("home_section_open_text")
    default: return L("home_section_off_text")
    }
}

/// "Show Secret Key": asks for the master password again, then shows the key kept in this iPhone's Keychain.
private struct SecretKeySheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var password = ""
    @State private var error: String?
    @State private var busy = false
    @State private var shown: String?
    private let stored = Keys.secretKey()

    var body: some View {
        StackNavigation {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if let shown {
                        Text(L("show_secret_key_shown")).font(PrefFont.title).foregroundStyle(Palette.onBackdropText).onBackdrop()
                        SecretKeyCard(secretKey: shown)
                        PrimaryButton(title: L("ios_done")) { dismiss() }
                    } else if stored == nil {
                        Text(L("secret_key_missing")).font(PrefFont.title).foregroundStyle(Palette.warn).onBackdrop()
                    } else {
                        Text(L("show_secret_key_ask")).font(PrefFont.title).foregroundStyle(Palette.onBackdropText).onBackdrop()
                        KcField(
                            label: L("master_password"), text: $password, secret: true, contentType: .password,
                            error: error, submitLabel: .go, onSubmit: reveal
                        )
                        PrimaryButton(title: L("show_secret_key"), busy: busy, enabled: !password.isEmpty, action: reveal)
                    }
                }
                .padding(20)
            }
            .dismissesKeyboardOnScroll()
            .navigationTitle(L("secret_key"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(L("ios_close")) { dismiss() }
                }
            }
            .keycoveScreen()
        }
        .sheetLook([.medium, .large], background: Palette.background)
        .preferredColorScheme(.dark)
    }

    private func reveal() {
        guard let key = stored, !password.isEmpty, !busy else { return }
        busy = true
        error = nil
        let secret = Data(password.utf8)
        Task { @MainActor in
            do {
                let ok = try await Session.shared.work { try KeycoveCore.checkMasterPassword(password: secret, secretKey: key) }
                if ok {
                    shown = key
                    password = ""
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

/// Changes the vault's master password: asks for the current one and the new one twice. The Secret
/// Key (for a two-secret vault) comes from this iPhone's Keychain, so it is not asked for. The new
/// password reaches the other devices on the next sync.
private struct ChangePasswordSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var current = ""
    @State private var next = ""
    @State private var confirm = ""
    @State private var error: String?
    @State private var busy = false
    @State private var done = false

    var body: some View {
        StackNavigation {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if done {
                        Text(L("master_password_changed")).font(PrefFont.title).foregroundStyle(Palette.onBackdropText).onBackdrop()
                        PrimaryButton(title: L("ios_done")) { dismiss() }
                    } else {
                        Text(L("change_master_password_text")).font(PrefFont.title).foregroundStyle(Palette.onBackdropText).onBackdrop()
                        KcField(
                            label: L("current_password"), text: $current, secret: true, contentType: .password,
                            submitLabel: .next, onSubmit: {}
                        )
                        KcField(
                            label: L("new_password"), text: $next, secret: true, contentType: .newPassword,
                            submitLabel: .next, onSubmit: {}
                        )
                        KcField(
                            label: L("confirm_password"), text: $confirm, secret: true, contentType: .newPassword,
                            error: error, submitLabel: .go, onSubmit: change
                        )
                        PrimaryButton(
                            title: L("change"), busy: busy,
                            enabled: !current.isEmpty && !next.isEmpty && !confirm.isEmpty, action: change
                        )
                    }
                }
                .padding(20)
            }
            .dismissesKeyboardOnScroll()
            .navigationTitle(L("change_master_password"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(L("ios_close")) { dismiss() }
                }
            }
            .keycoveScreen()
        }
        .sheetLook([.medium, .large], background: Palette.background)
        .preferredColorScheme(.dark)
    }

    private func change() {
        guard !current.isEmpty, !next.isEmpty, !confirm.isEmpty, !busy else { return }
        guard next == confirm else {
            error = L("passwords_dont_match")
            return
        }
        busy = true
        error = nil
        let currentData = Data(current.utf8)
        let nextData = Data(next.utf8)
        let key = Keys.secretKey() ?? ""
        Task { @MainActor in
            do {
                try await Session.shared.work {
                    try KeycoveCore.changeMasterPassword(current: currentData, newPassword: nextData, secretKey: key)
                }
                current = ""
                next = ""
                confirm = ""
                done = true
            } catch let wrong as KeycoveError where wrong.isWrongCredentials {
                error = L("wrong_master_password")
            } catch {
                self.error = describe(error)
            }
            busy = false
        }
    }
}

// MARK: - Tools

/// The helpers that work on the whole vault. (Android's `ToolsPage`.)
struct ToolsSettingsPage: View {
    @EnvironmentObject private var router: Router
    @EnvironmentObject private var session: Session
    @ObservedObject private var places = HomePlaces.shared

    var body: some View {
        PrefPage(title: L("home_tools")) {
            PrefIntro(L("settings_tools_intro"))
            PrefGroup {
                // On a phone the generator is on the floating bar.
                if router.regular {
                    tool(L("home_generator"), L("home_generator_text"), "wand.and.stars", homeGeneratorColor, .generator)
                    PrefDivider()
                }
                tool(L("home_audit"), L("home_audit_text"), "checkmark.shield", Palette.success, .audit)
                PrefDivider()
                tool(L("home_emails"), L("home_emails_text"), "envelope", PrefHue.sync, .emails)
                PrefDivider()
                tool(
                    L("home_protected_section"), sectionText(places.section),
                    places.section.state == "open" ? "lock.open" : "lock", PrefHue.appearance, .section
                )
                PrefDivider()
                tool(
                    L("home_trash"),
                    places.trashCount == 0 ? L("home_trash_empty_short") : Lp("home_trash_text", places.trashCount),
                    "trash", Palette.danger, .trash
                )
            }
        }
        .onAppear { places.refresh() }
    }

    private func tool(_ title: String, _ text: String, _ symbol: String, _ tint: Color, _ route: Route) -> some View {
        PrefRow(title: title, subtitle: text, symbol: symbol, tint: tint, action: { router.push(route) }) {
            PrefChevron()
        }
    }
}

// MARK: - Manage data

/// Settings › Manage data: what removes things in bulk. Items (a whole category to the trash, emptying the trash), the
/// sync provider's copy (stop syncing, or delete it there too), and this phone's vault. (Android's `ManageDataPage`.)
struct ManageDataPage: View {
    @EnvironmentObject private var session: Session
    @EnvironmentObject private var router: Router
    @ObservedObject private var sync = CloudSync.shared
    @ObservedObject private var places = HomePlaces.shared
    @State private var pickingKind = false
    @State private var trashingKind: String?
    @State private var confirmEmpty = false
    @State private var confirmStop = false
    @State private var confirmDeleteCloud = false
    @State private var deletingCloud = false
    @State private var confirmRemove = false

    private struct KindCount {
        let kind: String
        let name: String
        let count: Int
    }

    /// The kinds that have items, with how many, in the order the vault lists its kinds.
    private var kinds: [KindCount] {
        var counts: [String: Int] = [:]
        for item in session.all { counts[item.kind, default: 0] += 1 }
        return HomeKinds.all.compactMap { info in
            guard let count = counts[info.kind], count > 0 else { return nil }
            return KindCount(kind: info.kind, name: info.plural, count: count)
        }
    }

    var body: some View {
        PrefPage(title: L("manage_title")) {
            PrefGroup(L("manage_items"), note: L("manage_trash_category_text")) {
                PrefRow(
                    title: L("manage_trash_category"),
                    symbol: "tray.and.arrow.down",
                    tint: Palette.danger,
                    enabled: !kinds.isEmpty,
                    action: { pickingKind = true }
                ) {
                    PrefChevron()
                }
                PrefDivider()
                PrefRow(
                    title: L("manage_empty_trash"),
                    value: "\(places.trashCount)",
                    symbol: "trash.slash",
                    tint: Palette.danger,
                    enabled: places.trashCount > 0,
                    action: { confirmEmpty = true }
                )
            }

            if let provider = sync.status.provider {
                PrefGroup(L("manage_sync")) {
                    PrefRow(
                        title: L("manage_stop_sync"),
                        value: provider.name,
                        symbol: "icloud.slash",
                        tint: PrefHue.sync,
                        enabled: !deletingCloud,
                        action: { confirmStop = true }
                    )
                    PrefDivider()
                    PrefRow(
                        title: L("manage_delete_cloud", provider.name),
                        symbol: "xmark.icloud",
                        tint: Palette.danger,
                        titleColor: Palette.danger,
                        enabled: !deletingCloud,
                        action: { confirmDeleteCloud = true }
                    ) {
                        if deletingCloud { ProgressView() }
                    }
                }
            }

            PrefDangerGroup(L("manage_this_phone"), note: L("remove_vault_text")) {
                PrefRow(
                    title: L("remove_vault"),
                    symbol: "trash",
                    tint: Palette.danger,
                    titleColor: Palette.danger,
                    action: { confirmRemove = true }
                )
            }
        }
        .onAppear { places.refresh() }
        .confirmationDialog(L("manage_pick_category"), isPresented: $pickingKind, titleVisibility: .visible) {
            ForEach(kinds, id: \.kind) { entry in
                Button("\(entry.name) · \(entry.count)") { trashingKind = entry.kind }
            }
            Button(L("cancel"), role: .cancel) {}
        }
        .alert(
            trashingKind.map { L("manage_trash_category_q", HomeKinds.of($0)?.plural ?? $0) } ?? "",
            isPresented: Binding(get: { trashingKind != nil }, set: { if !$0 { trashingKind = nil } }),
            presenting: trashingKind
        ) { kind in
            Button(L("manage_move"), role: .destructive) { trash(kind: kind) }
            Button(L("cancel"), role: .cancel) {}
        } message: { kind in
            Text(Lp("manage_trash_category_count", session.all.filter { $0.kind == kind }.count))
        }
        .alert(L("home_empty_trash_q"), isPresented: $confirmEmpty) {
            Button(L("home_empty_trash"), role: .destructive) { emptyTrash() }
            Button(L("cancel"), role: .cancel) {}
        } message: {
            Text(Lp("home_empty_trash_text", places.trashCount))
        }
        .alert(L("manage_stop_sync_q"), isPresented: $confirmStop) {
            Button(L("manage_stop"), role: .destructive) { sync.disconnect() }
            Button(L("cancel"), role: .cancel) {}
        } message: {
            Text(L("manage_stop_sync_text", sync.status.provider?.name ?? ""))
        }
        .alert(L("manage_delete_cloud_q", sync.status.provider?.name ?? ""), isPresented: $confirmDeleteCloud) {
            Button(L("manage_delete"), role: .destructive) { deleteCloudCopy() }
            Button(L("cancel"), role: .cancel) {}
        } message: {
            Text(L("manage_delete_cloud_text", sync.status.provider?.name ?? ""))
        }
        .alert(L("remove_vault_q"), isPresented: $confirmRemove) {
            Button(L("remove"), role: .destructive) {
                router.popToRoot()
                removeVaultFromDevice()
            }
            Button(L("cancel"), role: .cancel) {}
        } message: {
            Text(L("remove_vault_warning"))
        }
    }

    private func trash(kind: String) {
        let ids = session.all.filter { $0.kind == kind }.map(\.id)
        guard !ids.isEmpty else { return }
        do {
            try KeycoveCore.trashItems(ids: ids)
            session.reload()
            places.refresh()
            Toaster.shared.show(L("manage_trashed"))
        } catch {
            Toaster.shared.show(describe(error))
        }
    }

    private func emptyTrash() {
        do {
            let count = try KeycoveCore.emptyTrash()
            Toaster.shared.show(Lp("home_trash_emptied", Int(count)))
            session.reload(quiet: true)
            places.refresh()
        } catch {
            Toaster.shared.show(describe(error))
        }
    }

    private func deleteCloudCopy() {
        guard let name = sync.status.provider?.name else { return }
        deletingCloud = true
        Task {
            let problem = await sync.removeCloudCopy()
            deletingCloud = false
            Toaster.shared.show(problem ?? L("manage_cloud_deleted", name))
        }
    }
}
