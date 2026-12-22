// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import AuthenticationServices
import KeycoveCore

/// Categories in the desktop's order; its Browser category is AutoFill here.
struct SettingsScreen: View {
    @EnvironmentObject private var router: Router
    @EnvironmentObject private var session: Session
    @ObservedObject private var sync = CloudSync.shared
    @ObservedObject private var look = Look.shared
    @ObservedObject private var profiles = ProfileList.shared
    @ObservedObject private var capture = ScreenCapture.shared
    @State private var autofillOn: Bool?
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        PrefPage(title: L("settings")) {
            if profiles.several {
                PrefGroup {
                    ProfileSwitchRow()
                }
            }

            if capture.allowance != .on {
                PrefGroup {
                    TimelineView(.periodic(from: Date(), by: 15)) { context in
                        PrefRow(
                            title: L("ios_capture_off_warning"),
                            subtitle: captureStatus(capture.allowance, now: context.date),
                            symbol: "exclamationmark.triangle",
                            tint: Palette.warn,
                            titleColor: Palette.warn,
                            action: { router.push(.settingsPage("security")) }
                        ) {
                            PrefChevron()
                        }
                    }
                }
            }

            // Split into groups: older toolchains cap a builder block at ten views.
            PrefGroup {
                Group {
                    topic("general", L("ios_settings_general"), prefLanguageName(), "gearshape", PrefHue.app)
                    PrefDivider()
                    topic("profiles", L("profiles"), profiles.several ? "\(profiles.all.count)" : nil, "person.2", PrefHue.app)
                    PrefDivider()
                    topic("security", L("section_security"), lockValue, "shield", PrefHue.security)
                    PrefDivider()
                    topic("master", L("master_password"), nil, "key", PrefHue.security)
                }
                PrefDivider()
                Group {
                    topic("protected", L("ios_settings_protected"), nil, "lock.shield", PrefHue.security)
                    PrefDivider()
                    topic(
                        "sync", L("manage_sync"), syncValue, Symbols.sync, PrefHue.sync,
                        valueColor: syncTrouble ? Palette.warn : Palette.dim
                    )
                    PrefDivider()
                    topic("import", L("import_title"), nil, "square.and.arrow.down", Color(rgb: 0x14B8A6))
                    PrefDivider()
                    topic("export", L("export_title"), nil, "square.and.arrow.up", Color(rgb: 0x22C55E))
                }
                PrefDivider()
                Group {
                    topic("autofill", L("settings_autofill"), autofillValue, Symbols.autofill, PrefHue.autofill)
                    PrefDivider()
                    topic("appearance", L("section_appearance"), prefAccentName(look.choice.accent), "paintpalette", PrefHue.appearance)
                    PrefDivider()
                    topic("about", L("ios_settings_about"), L("settings_version", appVersion), "info.circle", PrefHue.app)
                }
            }

            PrefGroup {
                topic("tools", L("home_tools"), nil, "wrench.and.screwdriver", PrefHue.tools)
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

    // MARK: Values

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

    private var syncValue: String {
        sync.status.provider?.name ?? prefSentence(L("settings_state_off"))
    }

    // MARK: The app

    private var appVersion: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
    }

    private func checkAutofill() async {
        autofillOn = await prefAutofillEnabled()
    }
}

func prefLanguageName() -> String {
    let code = Bundle.main.preferredLocalizations.first ?? prefSystemLanguageCode() ?? "en"
    let own = Locale(identifier: code).localizedString(forLanguageCode: code) ?? code
    return prefSentence(own)
}

/// Device language code (Locale.Language is iOS 16+).
private func prefSystemLanguageCode() -> String? {
    if #available(iOS 16.0, *) {
        return Locale.current.language.languageCode?.identifier
    }
    return Locale.current.languageCode
}

func prefOpenAppSettings() {
    guard let url = URL(string: UIApplication.openSettingsURLString) else { return }
    UIApplication.shared.open(url)
}

func prefAutofillEnabled() async -> Bool {
    await withCheckedContinuation { (continuation: CheckedContinuation<Bool, Never>) in
        ASCredentialIdentityStore.shared.getState { state in
            continuation.resume(returning: state.isEnabled)
        }
    }
}

/// Capitalizes the first letter only.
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

struct SettingsPageScreen: View {
    let page: String

    var body: some View {
        switch page {
        case "general": GeneralSettingsPage()
        case "profiles": ProfilesSettingsPage()
        case "security": SecuritySettingsPage()
        case "master": MasterPasswordSettingsPage()
        case "protected": ProtectedSettingsPage()
        case "sync": SyncSettingsPage()
        case "import", "transfer": ImportSettingsPage()
        case "export", "backup": ExportSettingsPage()
        case "autofill": AutofillSettingsPage()
        case "appearance": AppearanceSettingsPage()
        case "about": AboutSettingsPage()
        case "open_source": OpenSourceSettingsPage()
        case "report": ReportSettingsPage()
        case "tools": ToolsSettingsPage()
        case "manage": ManageDataPage()
        default: SettingsScreen()
        }
    }
}
