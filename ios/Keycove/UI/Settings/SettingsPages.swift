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
                    RowDivider()
                    step(2, "ios_autofill_step_2")
                    RowDivider()
                    step(3, "ios_autofill_step_3")
                }
            } else {
                Note(text: L("ios_autofill_note"), color: Palette.mute)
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
        .onChange(of: scenePhase) { _, phase in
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
            Text(L(key)).font(.kcCallout).foregroundStyle(Palette.dim).frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 16).padding(.vertical, 12)
    }
}

// MARK: - Security

/// When Keycove locks itself, whether Face ID opens it, the Secret Key, the protected section. (Android's `SecurityPage`.)
struct SecuritySettingsPage: View {
    @EnvironmentObject private var session: Session
    @EnvironmentObject private var router: Router
    @StateObject private var places = HomePlaces()
    @State private var choosingLock = false
    @State private var showingKey = false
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
                RowDivider()
                PrefSwitchRow(
                    title: L("lock_with_screen"),
                    subtitle: L("settings_lock_with_screen_text"),
                    symbol: "iphone.gen3",
                    tint: PrefHue.security,
                    isOn: Binding(get: { session.lockWithScreen }, set: { session.lockWithScreen = $0 })
                )
            }

            PrefGroup(L("settings_unlocking"), note: L("settings_master_note")) {
                let available = Biometry.available
                PrefRow(
                    title: L("settings_fingerprint"),
                    subtitle: L(available ? "settings_fingerprint_on_text" : "settings_fingerprint_off_text"),
                    symbol: Biometry.symbol,
                    tint: available ? Palette.success : Palette.mute,
                    action: nil
                ) {
                    if available && Biometric.canUnlock() {
                        Image(systemName: "checkmark").font(.system(size: 13, weight: .bold)).foregroundStyle(Palette.success)
                    }
                }
                RowDivider()
                PrefRow(
                    title: L("show_secret_key"),
                    subtitle: L("show_secret_key_text"),
                    symbol: "key",
                    tint: PrefHue.security,
                    action: { showingKey = true }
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
        .sheet(isPresented: $showingKey) { SecretKeySheet() }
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
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if let shown {
                        Text(L("show_secret_key_shown")).font(.kcCallout).foregroundStyle(Palette.dim)
                        SecretKeyCard(secretKey: shown)
                        PrimaryButton(title: L("ios_done")) { dismiss() }
                    } else if stored == nil {
                        Text(L("secret_key_missing")).font(.kcCallout).foregroundStyle(Palette.warn)
                    } else {
                        Text(L("show_secret_key_ask")).font(.kcCallout).foregroundStyle(Palette.dim)
                        KcField(
                            label: L("master_password"), text: $password, secret: true, contentType: .password,
                            error: error, submitLabel: .go, onSubmit: reveal
                        )
                        PrimaryButton(title: L("show_secret_key"), busy: busy, enabled: !password.isEmpty, action: reveal)
                    }
                }
                .padding(20)
            }
            .scrollDismissesKeyboard(.interactively)
            .navigationTitle(L("secret_key"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(L("ios_close")) { dismiss() }
                }
            }
            .keycoveScreen()
        }
        .presentationDetents([.medium, .large])
        .presentationBackground(Palette.background)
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

// MARK: - Tools

/// The helpers that work on the whole vault. (Android's `ToolsPage`.)
struct ToolsSettingsPage: View {
    @EnvironmentObject private var router: Router
    @EnvironmentObject private var session: Session
    @StateObject private var places = HomePlaces()

    var body: some View {
        PrefPage(title: L("home_tools")) {
            PrefIntro(L("settings_tools_intro"))
            PrefGroup {
                tool(L("home_generator"), L("home_generator_text"), "wand.and.stars", homeGeneratorColor, .generator)
                RowDivider()
                tool(L("home_audit"), L("home_audit_text"), "checkmark.shield", Palette.success, .audit)
                RowDivider()
                tool(L("home_emails"), L("home_emails_text"), "envelope", PrefHue.sync, .emails)
                RowDivider()
                tool(
                    L("home_protected_section"), sectionText(places.section),
                    places.section.state == "open" ? "lock.open" : "lock", PrefHue.appearance, .section
                )
                RowDivider()
                tool(
                    L("home_trash"),
                    places.trashCount == 0 ? L("home_trash_empty_short") : Lp("home_trash_text", places.trashCount),
                    "trash", Palette.danger, .trash
                )
            }
        }
        .onAppear { places.refresh() }
        .onReceive(session.$all) { _ in places.refresh() }
    }

    private func tool(_ title: String, _ text: String, _ symbol: String, _ tint: Color, _ route: Route) -> some View {
        PrefRow(title: title, subtitle: text, symbol: symbol, tint: tint, action: { router.push(route) }) {
            PrefChevron()
        }
    }
}
