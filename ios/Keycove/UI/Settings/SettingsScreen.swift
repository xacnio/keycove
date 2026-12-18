import SwiftUI
import AuthenticationServices
import KeycoveCore

/// The settings: topics first, each opening its own page. (Android's `SettingsScreen`.)
struct SettingsScreen: View {
    @EnvironmentObject private var router: Router
    @EnvironmentObject private var session: Session
    @ObservedObject private var sync = CloudSync.shared
    @ObservedObject private var look = Look.shared
    @State private var autofillOn: Bool?
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        PrefPage(title: L("settings")) {
            PrefGroup {
                topic("autofill", L("settings_autofill"), autofillValue, "key.viewfinder", PrefHue.autofill)
                PrefDivider()
                topic("security", L("section_security"), lockValue, "shield", PrefHue.security)
                PrefDivider()
                topic(
                    "sync", L("settings_sync_backup"), syncValue, "arrow.triangle.2.circlepath.icloud", PrefHue.sync,
                    valueColor: syncTrouble ? Palette.warn : Palette.dim
                )
                PrefDivider()
                topic("appearance", L("section_appearance"), prefAccentName(look.choice.accent), "paintpalette", PrefHue.appearance)
                PrefDivider()
                topic("tools", L("home_tools"), nil, "wrench.and.screwdriver", PrefHue.tools)
            }

            WatchSettingsGroup()

            PrefGroup(L("settings_app"), note: L("ios_settings_language_text")) {
                PrefRow(
                    title: L("settings_language"),
                    value: languageName,
                    symbol: "globe",
                    tint: PrefHue.app,
                    action: openAppSettings
                ) {
                    Image(systemName: "arrow.up.forward").font(.system(size: 13, weight: .semibold)).foregroundStyle(Palette.mute)
                }
                PrefDivider()
                PrefRow(
                    title: L("settings_about"),
                    value: L("settings_version", appVersion),
                    symbol: "info.circle",
                    tint: PrefHue.app,
                    action: { router.push(.settingsPage("about")) }
                ) {
                    PrefChevron()
                }
            }

            PrefGroup {
                PrefRow(
                    title: L("manage_title"),
                    symbol: "trash",
                    tint: Palette.danger,
                    action: { router.push(.settingsPage("manage")) }
                ) {
                    PrefChevron()
                }
            }
        }
        .homeTabBar(.settings)
        .onAppear { Task { await checkAutofill() } }
        .onChangeCompat(of: scenePhase) { _, phase in
            if phase == .active { Task { await checkAutofill() } }
        }
    }

    private func topic(
        _ page: String, _ title: String, _ value: String?, _ symbol: String, _ tint: Color, valueColor: Color = Palette.dim
    ) -> some View {
        PrefRow(title: title, value: value, valueColor: valueColor, symbol: symbol, tint: tint, action: { router.push(.settingsPage(page)) }) {
            PrefChevron()
        }
    }

    // MARK: Values (one short line each, at the row's end)

    private var autofillValue: String? {
        guard let autofillOn else { return nil }
        return prefSentence(L(autofillOn ? "settings_state_on" : "settings_state_off"))
    }

    private var lockValue: String {
        switch session.lockMinutes {
        case 0: return L("settings_sum_lock_never")
        case 60: return L("settings_sum_lock_hour")
        default: return L("settings_sum_lock_minutes", session.lockMinutes)
        }
    }

    private var syncTrouble: Bool {
        let status = sync.status
        return status.provider != nil && !status.busy && (status.error != nil || status.needsSignIn || !status.conflict.isEmpty)
    }

    /// The provider's name, or Off.
    private var syncValue: String {
        sync.status.provider?.name ?? prefSentence(L("settings_state_off"))
    }

    // MARK: The app

    private var languageName: String {
        let code = Bundle.main.preferredLocalizations.first ?? systemLanguageCode ?? "en"
        let own = Locale(identifier: code).localizedString(forLanguageCode: code) ?? code
        return prefSentence(own)
    }

    /// The device's language, as a code (`Locale.Language` is iOS 16's).
    private var systemLanguageCode: String? {
        if #available(iOS 16.0, *) {
            return Locale.current.language.languageCode?.identifier
        }
        return Locale.current.languageCode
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
        case "about": AboutSettingsPage()
        case "manage": ManageDataPage()
        case "open_source": OpenSourceSettingsPage()
        default: SettingsScreen()
        }
    }
}
