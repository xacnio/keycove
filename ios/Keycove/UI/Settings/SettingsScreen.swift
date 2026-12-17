import SwiftUI
import AuthenticationServices
import KeycoveCore

/// The settings: topics first, each opening its own page. (Android's `SettingsScreen`.)
struct SettingsScreen: View {
    @EnvironmentObject private var router: Router
    @EnvironmentObject private var session: Session
    @ObservedObject private var sync = CloudSync.shared
    @ObservedObject private var look = Look.shared
    @StateObject private var places = HomePlaces()
    @State private var autofillOn: Bool?
    @State private var confirmRemove = false
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        PrefPage(title: L("settings")) {
            PrefIntro(L("settings_home_intro"))

            PrefGroup {
                topic("autofill", L("settings_autofill"), autofillSummary, "key.viewfinder", PrefHue.autofill)
                RowDivider()
                topic("security", L("section_security"), securitySummary, "shield", PrefHue.security)
                RowDivider()
                topic("sync", L("settings_sync_backup"), syncSummary, "arrow.triangle.2.circlepath.icloud", PrefHue.sync)
                RowDivider()
                topic("appearance", L("section_appearance"), lookSummary, "paintpalette", PrefHue.appearance)
                RowDivider()
                topic("tools", L("home_tools"), toolsSummary, "wrench.and.screwdriver", PrefHue.tools)
            }

            PrefGroup(L("settings_app")) {
                PrefRow(
                    title: L("settings_language"),
                    subtitle: L("ios_settings_language_text"),
                    detail: languageName,
                    symbol: "globe",
                    tint: PrefHue.app,
                    action: openAppSettings
                ) {
                    Image(systemName: "arrow.up.forward").font(.system(size: 13, weight: .semibold)).foregroundStyle(Palette.mute)
                }
                RowDivider()
                PrefRow(title: L("settings_version", appVersion), symbol: "info.circle", tint: PrefHue.app)
            }

            PrefDangerGroup(L("settings_danger")) {
                PrefRow(
                    title: L("remove_vault"),
                    subtitle: L("remove_vault_text"),
                    symbol: "trash",
                    tint: Palette.danger,
                    titleColor: Palette.danger,
                    action: { confirmRemove = true }
                )
            }
        }
        .onAppear {
            places.refresh()
            Task { await checkAutofill() }
        }
        .onReceive(session.$all) { _ in places.refresh() }
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { Task { await checkAutofill() } }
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

    private func topic(_ page: String, _ title: String, _ summary: String, _ symbol: String, _ tint: Color) -> some View {
        PrefRow(title: title, subtitle: summary, symbol: symbol, tint: tint, action: { router.push(.settingsPage(page)) }) {
            PrefChevron()
        }
    }

    // MARK: Summaries

    private var autofillSummary: String {
        guard let autofillOn else { return L("settings_autofill") }
        return prefSentence(L("settings_sum_autofill", L(autofillOn ? "settings_state_on" : "settings_state_off")))
    }

    private var securitySummary: String {
        let lock: String
        switch session.lockMinutes {
        case 0: lock = L("settings_sum_lock_never")
        case 60: lock = L("settings_sum_lock_hour")
        default: lock = L("settings_sum_lock_minutes", session.lockMinutes)
        }
        return Biometric.canUnlock() ? lock + " · " + L("settings_sum_fingerprint") : lock
    }

    private var syncSummary: String {
        let status = sync.status
        if !status.connected { return L("settings_sum_drive_off") }
        if status.busy { return L("settings_sum_drive_syncing") }
        if status.error != nil { return L("settings_sum_drive_problem") }
        if status.lastSync > 0 { return L("settings_sum_drive_synced", relativeTime(status.lastSync)) }
        return L("settings_sum_drive_never")
    }

    private var lookSummary: String {
        let accent = prefAccentName(look.choice.accent)
        let background: String
        switch look.wallpaper {
        case .clouds(let id): background = prefBackdropName(id)
        case .photo(let id): background = prefPhotoName(id)
        case .custom: background = L("your_picture")
        }
        return accent + " · " + background
    }

    private var toolsSummary: String {
        var parts = [L("settings_sum_tools")]
        switch places.section.state {
        case "locked": parts.append(L("settings_sum_section_locked"))
        case "open": parts.append(L("settings_sum_section_open"))
        default: break
        }
        if places.trashCount == 0 { parts.append(L("settings_sum_trash_empty")) }
        return parts.joined(separator: " · ")
    }

    // MARK: The app

    private var languageName: String {
        let code = Bundle.main.preferredLocalizations.first ?? Locale.current.language.languageCode?.identifier ?? "en"
        let own = Locale(identifier: code).localizedString(forLanguageCode: code) ?? code
        return prefSentence(own)
    }

    private var appVersion: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
    }

    private func openAppSettings() {
        guard let url = URL(string: UIApplication.openSettingsURLString) else { return }
        UIApplication.shared.open(url)
    }

    private func checkAutofill() async {
        autofillOn = await prefAutofillEnabled()
    }
}

/// Whether Keycove is switched on as an AutoFill provider in the Settings app.
func prefAutofillEnabled() async -> Bool {
    await withCheckedContinuation { (continuation: CheckedContinuation<Bool, Never>) in
        ASCredentialIdentityStore.shared.getState { state in
            continuation.resume(returning: state.isEnabled)
        }
    }
}

/// "On" for "on": the first letter up, the rest as it is.
func prefSentence(_ text: String) -> String {
    guard let first = text.first else { return text }
    return first.uppercased() + text.dropFirst()
}

func prefAccentName(_ id: String) -> String {
    switch id {
    case "blue": return L("accent_blue")
    case "cyan": return L("accent_cyan")
    case "green": return L("accent_green")
    case "amber": return L("accent_amber")
    case "orange": return L("accent_orange")
    case "pink": return L("accent_pink")
    case "red": return L("accent_red")
    default: return L("accent_indigo")
    }
}

func prefBackdropName(_ id: String) -> String {
    switch id {
    case "ocean": return L("bg_ocean")
    case "sunset": return L("bg_sunset")
    case "forest": return L("bg_forest")
    case "plain": return L("bg_plain")
    case "violet": return L("bg_violet")
    default: return L("bg_aurora")
    }
}

func prefPhotoName(_ id: String) -> String {
    switch id {
    case "ocean": return L("photo_ocean")
    case "dusk": return L("photo_dusk")
    case "aurora": return L("photo_aurora")
    default: return L("photo_nebula")
    }
}

/// One page of the settings, by the name the route carries.
struct SettingsPageScreen: View {
    let page: String

    var body: some View {
        switch page {
        case "autofill": AutofillSettingsPage()
        case "security": SecuritySettingsPage()
        case "sync", "backup": SyncSettingsPage()
        case "appearance": AppearanceSettingsPage()
        case "tools": ToolsSettingsPage()
        default: SettingsScreen()
        }
    }
}
