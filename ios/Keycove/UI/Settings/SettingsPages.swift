// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import KeycoveCore

// MARK: - AutoFill

/// Apps can't enable AutoFill themselves: show its state and where to turn it on.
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

            // iOS 26.2+ offers Keycove new passwords; the extension reads SavePasswordSupport.defaultsKey.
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

            NeverSaveGroup()

            SiteIconsGroup()

            // iOS 18 asks in place, iOS 17 opens the providers list, older opens Keycove's page.
            if enabled == false {
                PrimaryButton(title: L("onboard_set_up")) {
                    Task {
                        if await AutofillSetup.turnOn() == .on { enabled = true }
                    }
                }
            } else {
                PrimaryButton(title: L("ios_open_settings")) {
                    prefOpenAppSettings()
                }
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

/// Sites never offered a save. Stored in the vault, so synced.
private struct NeverSaveGroup: View {
    @EnvironmentObject private var session: Session
    @State private var sites: [String] = []

    var body: some View {
        PrefGroup(L("never_save_title"), note: L("never_save_note")) {
            if sites.isEmpty {
                Text(L("never_save_empty"))
                    .font(PrefFont.subtitle)
                    .foregroundStyle(Palette.dim)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 16).padding(.vertical, 14)
            } else {
                ForEach(Array(sites.enumerated()), id: \.element) { index, site in
                    if index > 0 { PrefDivider() }
                    PrefRow(title: site, symbol: "globe", tint: PrefHue.autofill, action: nil) {
                        QuietButton(L("never_save_remove"), color: Palette.dim) { remove(site) }
                    }
                }
            }
        }
        .task { await load() }
    }

    /// Off the main thread; empty while locked.
    private func load() async {
        sites = (try? await session.work { try KeycoveCore.neverSaveList() }) ?? []
    }

    private func remove(_ site: String) {
        Task {
            do {
                let changed = try await session.work { try KeycoveCore.setNeverSaveSite(siteOrUrl: site, on: false) }
                if changed { CloudSync.shared.soon() }
            } catch {
                Toaster.shared.show(describe(error))
            }
            await load()
        }
    }
}

private struct SiteIconsGroup: View {
    @EnvironmentObject private var session: Session
    @State private var iconStatus: String?

    var body: some View {
        PrefGroup(L("site_icons"), note: iconStatus) {
            PrefSwitchRow(
                title: L("fetch_site_icons"),
                subtitle: L("fetch_site_icons_text"),
                symbol: "globe",
                tint: PrefHue.security,
                isOn: Binding(get: { session.fetchSiteIcons }, set: { session.fetchSiteIcons = $0 })
            )
        }
        // Polled every second while open.
        .task(id: session.fetchSiteIcons) {
            while !Task.isCancelled {
                iconStatus = Session.shared.fetchSiteIcons ? KeycoveCore.siteIconStatus() : nil
                try? await Task.sleep(nanoseconds: 1_000_000_000)
            }
        }
    }
}

// MARK: - General

struct GeneralSettingsPage: View {
    @ObservedObject private var renewalAlerts = RenewalNotifications.shared
    @State private var choosingHour = false
    @Environment(\.look) private var look
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        PrefPage(title: L("ios_settings_general")) {
            PrefGroup(note: L("ios_settings_language_text")) {
                PrefRow(
                    title: L("settings_language"),
                    value: prefLanguageName(),
                    symbol: "globe",
                    tint: PrefHue.app,
                    action: prefOpenAppSettings
                ) {
                    Image(systemName: "arrow.up.forward").font(.system(size: 13, weight: .semibold)).foregroundStyle(Palette.mute)
                }
            }

            PrefGroup(L("ios_renewal_group"), note: L("ios_renewal_notifications_text")) {
                PrefSwitchRow(
                    title: L("ios_renewal_notifications"),
                    symbol: "bell.badge",
                    tint: PrefHue.tools,
                    isOn: Binding(get: { renewalAlerts.enabled }, set: { renewalAlerts.setEnabled($0) })
                )
                if renewalAlerts.enabled {
                    PrefDivider()
                    PrefRow(
                        title: L("ios_renewal_time"),
                        value: RenewalNotifications.hourLabel(renewalAlerts.hour),
                        valueColor: look.accentText,
                        symbol: "clock",
                        tint: PrefHue.tools,
                        action: { choosingHour = true }
                    ) {
                        PrefChevron()
                    }
                    if renewalAlerts.undecided {
                        // Never asked yet: the prompt doesn't come by itself at launch.
                        PrefDivider()
                        PrefRow(
                            title: L("ios_renewal_allow"),
                            symbol: "bell",
                            tint: PrefHue.tools,
                            titleColor: look.accentText,
                            action: { renewalAlerts.allow() }
                        )
                    } else if renewalAlerts.denied {
                        PrefDivider()
                        PrefRow(
                            title: L("ios_renewal_denied"),
                            subtitle: L("ios_renewal_denied_text"),
                            symbol: "bell.slash",
                            tint: Palette.warn,
                            titleColor: Palette.warn
                        ) {
                            QuietButton(L("ios_open_settings")) { prefOpenAppSettings() }
                        }
                    }
                }
            }

            WatchSettingsGroup()

            PrefGroup {
                PrefRow(
                    title: L("onboard_reopen"),
                    symbol: "checklist",
                    tint: PrefHue.app,
                    action: { Onboarding.shared.reopen() }
                ) {
                    PrefChevron()
                }
            }
        }
        // Re-check on return from the Settings app.
        .task { await renewalAlerts.recheck() }
        .onChangeCompat(of: scenePhase) { _, phase in
            if phase == .active { Task { await renewalAlerts.recheck() } }
        }
        .confirmationDialog(L("ios_renewal_time"), isPresented: $choosingHour, titleVisibility: .visible) {
            ForEach(RenewalNotifications.hourChoices, id: \.self) { hour in
                Button(RenewalNotifications.hourLabel(hour) + (hour == renewalAlerts.hour ? "  ✓" : "")) {
                    renewalAlerts.setHour(hour)
                }
            }
            Button(L("cancel"), role: .cancel) {}
        }
    }
}

// MARK: - Security

struct SecuritySettingsPage: View {
    @EnvironmentObject private var session: Session
    @State private var choosingLock = false
    @State private var choosingLeave = false
    @State private var choosingClipboard = false
    @State private var choosingReveal = false
    @State private var clipboardSeconds = Session.clipboardSeconds
    @State private var revealSeconds = Session.revealSeconds
    @State private var spotlight = SpotlightIndex.enabled
    @State private var biometricOn = Biometric.enabled
    @State private var askingBiometric = false
    @ObservedObject private var capture = ScreenCapture.shared
    @State private var choosingCapture = false
    /// Off choice awaiting the master password (Face ID unavailable or declined).
    @State private var captureAsk: ScreenCapture.Choice?
    @Environment(\.look) private var look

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
                PrefDivider()
                PrefRow(
                    title: L("settings_clipboard"),
                    subtitle: L("settings_clipboard_text"),
                    detail: secondsLabel(clipboardSeconds),
                    detailColor: look.accentText,
                    symbol: "doc.on.clipboard",
                    tint: PrefHue.security,
                    action: { choosingClipboard = true }
                ) {
                    PrefChevron()
                }
                PrefDivider()
                PrefRow(
                    title: L("settings_reveal"),
                    subtitle: L("settings_reveal_text"),
                    detail: secondsLabel(revealSeconds),
                    detailColor: look.accentText,
                    symbol: "eye.slash",
                    tint: PrefHue.security,
                    action: { choosingReveal = true }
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
                                if on {
                                    askingBiometric = true
                                } else {
                                    Biometric.enabled = false
                                    biometricOn = false
                                }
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
            }

            PrefGroup {
                // Counts down "Off · 12 min left".
                TimelineView(.periodic(from: Date(), by: 15)) { context in
                    PrefRow(
                        title: L("ios_capture_protection"),
                        subtitle: L("ios_capture_protection_text"),
                        detail: captureStatus(capture.allowance, now: context.date),
                        detailColor: capture.allowance == .on ? look.accentText : Palette.warn,
                        symbol: "record.circle",
                        tint: PrefHue.security,
                        action: { choosingCapture = true }
                    ) {
                        PrefChevron()
                    }
                }
            }

            PrefGroup {
                PrefSwitchRow(
                    title: L("settings_spotlight"),
                    subtitle: L("settings_spotlight_text"),
                    symbol: "magnifyingglass",
                    tint: PrefHue.security,
                    isOn: Binding(
                        get: { spotlight },
                        set: { on in
                            spotlight = on
                            SpotlightIndex.enabled = on
                            if on { SpotlightIndex.refresh(items: session.all) }
                        }
                    )
                )
            }
        }
        .confirmationDialog(L("ios_capture_protection"), isPresented: $choosingCapture, titleVisibility: .visible) {
            ForEach(ScreenCapture.Choice.allCases) { choice in
                Button(choice.label + (captureChosen(choice) ? "  ✓" : "")) { pickCapture(choice) }
            }
            Button(L("cancel"), role: .cancel) {}
        }
        .sheet(isPresented: $askingBiometric) {
            BiometricPasswordSheet {
                Biometric.enabled = true
                biometricOn = true
            }
        }
        .sheet(item: $captureAsk) { choice in
            CapturePasswordSheet(choice: choice)
        }
        .confirmationDialog(L("settings_clipboard"), isPresented: $choosingClipboard, titleVisibility: .visible) {
            ForEach(Session.clipboardOptions, id: \.self) { seconds in
                Button(secondsLabel(seconds) + (seconds == clipboardSeconds ? "  ✓" : "")) {
                    Session.clipboardSeconds = seconds
                    clipboardSeconds = seconds
                }
            }
            Button(L("cancel"), role: .cancel) {}
        }
        .confirmationDialog(L("settings_reveal"), isPresented: $choosingReveal, titleVisibility: .visible) {
            ForEach(Session.revealOptions, id: \.self) { seconds in
                Button(secondsLabel(seconds) + (seconds == revealSeconds ? "  ✓" : "")) {
                    Session.revealSeconds = seconds
                    revealSeconds = seconds
                }
            }
            Button(L("cancel"), role: .cancel) {}
        }
        .confirmationDialog(L("settings_auto_lock"), isPresented: $choosingLock, titleVisibility: .visible) {
            ForEach(Session.lockOptions, id: \.self) { minutes in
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
    }

    private func secondsLabel(_ seconds: Int) -> String {
        seconds == 60 ? L("one_minute") : L("seconds_n", seconds)
    }

    /// Timed allowances tick none; the row shows what's left.
    private func captureChosen(_ choice: ScreenCapture.Choice) -> Bool {
        switch capture.allowance {
        case .on: return choice == .on
        case .untilLock: return choice == .offUntilLock
        case .permanent: return choice == .offAlways
        case .timed: return false
        }
    }

    /// On at once; Off needs Face ID or the master password.
    private func pickCapture(_ choice: ScreenCapture.Choice) {
        Task { @MainActor in
            if choice == .on {
                do { try await capture.choose(.on) } catch { Toaster.shared.show(describe(error)) }
                return
            }
            if Biometric.canUnlock(), await CaptureConfirm.biometric() {
                do { try await capture.choose(choice) } catch { Toaster.shared.show(describe(error)) }
            } else {
                captureAsk = choice
            }
        }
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

// MARK: - Master password

struct MasterPasswordSettingsPage: View {
    @State private var showingKey = false
    @State private var changingPassword = false
    @State private var choosingCost = false
    @State private var cost: UnlockCost?

    var body: some View {
        PrefPage(title: L("master_password")) {
            PrefGroup {
                PrefRow(
                    title: L("change_master_password"),
                    subtitle: L("change_master_password_text"),
                    symbol: Symbols.masterPassword,
                    tint: PrefHue.security,
                    action: { changingPassword = true }
                ) {
                    PrefChevron()
                }
                PrefDivider()
                PrefRow(
                    title: L("settings_unlock_cost"),
                    subtitle: cost.map { cost in cost.current.flatMap { cost.levels.indices.contains(Int($0)) ? cost.levels[Int($0)].name : nil } ?? cost.summary },
                    symbol: "speedometer",
                    tint: PrefHue.security,
                    action: { choosingCost = true }
                ) {
                    PrefChevron()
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
            }
        }
        .task(id: choosingCost) {
            cost = try? await Session.shared.work { try KeycoveCore.unlockCost() }
        }
        .sheet(isPresented: $choosingCost) { UnlockCostSheet() }
        .sheet(isPresented: $showingKey) { SecretKeySheet() }
        .sheet(isPresented: $changingPassword) { ChangePasswordSheet() }
    }
}

// MARK: - Protected and technical

struct ProtectedSettingsPage: View {
    @EnvironmentObject private var router: Router
    @ObservedObject private var places = HomePlaces.shared
    @ObservedObject private var lookModel = Look.shared

    var body: some View {
        PrefPage(title: L("ios_settings_protected")) {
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

            PrefGroup {
                PrefSwitchRow(
                    title: L("hide_technical"),
                    subtitle: L("hide_technical_text"),
                    symbol: "server.rack",
                    tint: PrefHue.security,
                    isOn: Binding(get: { lookModel.hideTechnical }, set: { lookModel.setHideTechnical($0) })
                )
            }
        }
        .onAppear { places.refresh() }
    }
}

/// Re-asks the master password, then shows the Secret Key from the Keychain.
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
        .preferredColorScheme(Palette.scheme)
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

enum CaptureConfirm {
    /// Reads the biometric-bound key so a changed biometry set can't pass. False: ask the password.
    static func biometric() async -> Bool {
        do {
            _ = try await Task.detached(priority: .userInitiated) {
                try Keys.openBiometric(reason: L("ios_capture_protection"))
            }.value
            return true
        } catch {
            return false
        }
    }
}

/// Before a face or finger may open the vault or its section.
struct BiometricPasswordSheet: View {
    let onDone: () -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var password = ""
    @State private var error: String?
    @State private var busy = false

    var body: some View {
        StackNavigation {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    Text(L("biometric_on_text")).font(PrefFont.title).foregroundStyle(Palette.onBackdropText).onBackdrop()
                    KcField(
                        label: L("master_password"), text: $password, secret: true, contentType: .password,
                        error: error, submitLabel: .go, onSubmit: confirm
                    )
                    PrimaryButton(title: L("export_next"), busy: busy, enabled: !password.isEmpty, action: confirm)
                }
                .padding(20)
            }
            .dismissesKeyboardOnScroll()
            .navigationTitle(L("settings_fingerprint"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(L("cancel")) { dismiss() }
                }
            }
            .keycoveScreen()
        }
        .sheetLook([.medium, .large], background: Palette.background)
        .preferredColorScheme(Palette.scheme)
    }

    private func confirm() {
        guard !password.isEmpty, !busy else { return }
        busy = true
        error = nil
        let secret = Data(password.utf8)
        let key = Keys.secretKey() ?? ""
        Task { @MainActor in
            do {
                if try await Session.shared.work({ try KeycoveCore.checkMasterPassword(password: secret, secretKey: key) }) {
                    password = ""
                    onDone()
                    dismiss()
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

private struct CapturePasswordSheet: View {
    let choice: ScreenCapture.Choice
    @Environment(\.dismiss) private var dismiss
    @State private var password = ""
    @State private var error: String?
    @State private var busy = false

    var body: some View {
        StackNavigation {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    Text(L("ios_capture_password_text")).font(PrefFont.title).foregroundStyle(Palette.onBackdropText).onBackdrop()
                    Text(choice.label).font(PrefFont.subtitle).foregroundStyle(Palette.warn).onBackdrop()
                    KcField(
                        label: L("master_password"), text: $password, secret: true, contentType: .password,
                        error: error, submitLabel: .go, onSubmit: confirm
                    )
                    PrimaryButton(title: L("export_next"), busy: busy, enabled: !password.isEmpty, action: confirm)
                }
                .padding(20)
            }
            .dismissesKeyboardOnScroll()
            .navigationTitle(L("ios_capture_protection"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(L("cancel")) { dismiss() }
                }
            }
            .keycoveScreen()
        }
        .sheetLook([.medium, .large], background: Palette.background)
        .preferredColorScheme(Palette.scheme)
    }

    private func confirm() {
        guard !password.isEmpty, !busy else { return }
        busy = true
        error = nil
        let secret = Data(password.utf8)
        let key = Keys.secretKey() ?? ""
        Task { @MainActor in
            do {
                let right = try await Session.shared.work { try KeycoveCore.checkMasterPassword(password: secret, secretKey: key) }
                if right {
                    password = ""
                    try await ScreenCapture.shared.choose(choice)
                    dismiss()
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

/// Argon2id cost. Items aren't re-encrypted; phones offer only levels they can afford.
private struct UnlockCostSheet: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(\.look) private var look
    @State private var cost: UnlockCost?
    @State private var chosen: Int?
    @State private var password = ""
    @State private var error: String?
    @State private var busy = false
    @State private var done = false

    var body: some View {
        StackNavigation {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if done {
                        Text(L("unlock_cost_done")).font(PrefFont.title).foregroundStyle(Palette.onBackdropText).onBackdrop()
                        PrimaryButton(title: L("ios_done")) { dismiss() }
                    } else if let cost {
                        Text(L("unlock_cost_intro")).font(PrefFont.title).foregroundStyle(Palette.onBackdropText).onBackdrop()
                        Text(cost.summary).font(PrefFont.subtitle).foregroundStyle(Palette.dim).onBackdrop()
                        if cost.current == nil {
                            Text(L("unlock_cost_custom")).font(PrefFont.subtitle).foregroundStyle(Palette.warn).onBackdrop()
                        }
                        Panel {
                            ForEach(Array(cost.levels.enumerated()), id: \.offset) { index, level in
                                if index > 0 { PrefDivider() }
                                PrefRow(
                                    title: level.name,
                                    subtitle: level.about,
                                    symbol: chosen == index ? "largecircle.fill.circle" : "circle",
                                    tint: chosen == index ? look.accentText : Palette.mute,
                                    action: { chosen = index }
                                ) { EmptyView() }
                            }
                        }
                        KcField(
                            label: L("master_password"), text: $password, secret: true, contentType: .password,
                            error: error, submitLabel: .go, onSubmit: apply
                        )
                        PrimaryButton(title: L("unlock_cost_apply"), busy: busy, enabled: !password.isEmpty && chosen != nil, action: apply)
                    } else {
                        ProgressView().frame(maxWidth: .infinity)
                    }
                }
                .padding(20)
            }
            .dismissesKeyboardOnScroll()
            .navigationTitle(L("settings_unlock_cost"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(L("ios_close")) { dismiss() }
                }
            }
            .keycoveScreen()
        }
        .sheetLook([.large], background: Palette.background)
        .preferredColorScheme(Palette.scheme)
        .task {
            cost = try? await Session.shared.work { try KeycoveCore.unlockCost() }
            chosen = cost?.current.map { Int($0) }
        }
    }

    private func apply() {
        guard let chosen, !password.isEmpty, !busy else { return }
        busy = true
        error = nil
        let secret = Data(password.utf8)
        let key = Keys.secretKey() ?? ""
        Task { @MainActor in
            do {
                try await Session.shared.work {
                    try KeycoveCore.setUnlockCost(level: UInt32(chosen), password: secret, secretKey: key)
                }
                password = ""
                done = true
            } catch {
                self.error = describe(error)
            }
            busy = false
        }
    }
}

/// The Secret Key comes from the Keychain, so only the passwords are asked.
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
        .preferredColorScheme(Palette.scheme)
    }

    private func change() {
        guard !current.isEmpty, !next.isEmpty, !confirm.isEmpty, !busy else { return }
        let currentData = Data(current.utf8)
        let nextData = Data(next.utf8)
        // Core rules: 10+ chars, typed twice, at least fair without a Secret Key. Change re-checks.
        let passwordOnly = !KeycoveCore.vaultNeedsSecretKey()
        if let problem = KeycoveCore.checkNewMasterPassword(password: nextData, confirm: Data(confirm.utf8), passwordOnly: passwordOnly) {
            error = problem.message
            return
        }
        busy = true
        error = nil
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
                    L("archive"),
                    session.archived.isEmpty ? L("archive_empty") : Lp("home_trash_text", session.archived.count),
                    "archivebox", PrefHue.app, .archive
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
