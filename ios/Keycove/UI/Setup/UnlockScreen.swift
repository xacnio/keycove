// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import UIKit
import KeycoveCore

/// Deletes the vault on this device only (lost password or key): stops sync, removes file and keys.
@MainActor
func removeVaultFromDevice() {
    CloudSync.shared.disconnect()
    try? KeycoveCore.deleteVault()
    Keys.clearAll()
    // The protected section's Face ID key goes with the vault.
    SectionKeys.clear()
    SpotlightIndex.clear()
    // Other profiles' sync no longer keeps this one's old vault alongside.
    ProfileList.shared.forgetVault()
    Session.shared.refresh()
}

/// Offers biometrics at once and again on each return from the background.
struct UnlockScreen: View {
    var subtitle: String?

    @EnvironmentObject private var session: Session
    @ObservedObject private var profiles = ProfileList.shared
    @Environment(\.scenePhase) private var phase
    @Environment(\.look) private var look
    @State private var addingProfile = false
    @State private var password = ""
    @State private var secretKeyText = ""
    @State private var busy = false
    @State private var error: String?
    @State private var resetting = false
    /// Not a wrong password: something the developer should hear about.
    @State private var broken = false
    @State private var reporting = false
    @State private var prompting = false
    @State private var wasInBackground = false
    @State private var biometricReady = false
    @State private var storedKey: String?
    @State private var vaultNeedsKey = true

    private var needsSecretKey: Bool { vaultNeedsKey && storedKey == nil }
    private var canUnlock: Bool {
        !password.isEmpty && (!needsSecretKey || !secretKeyText.trimmingCharacters(in: .whitespaces).isEmpty)
    }

    var body: some View {
        ScrollView {
            VStack(spacing: 0) {
                AppLogo(size: 68).padding(.top, 72)
                Text(L("welcome_back"))
                    .font(.kcTitle)
                    .foregroundStyle(Palette.text).onBackdrop()
                    .padding(.top, 20)
                Text(subtitle ?? L("unlock_hint"))
                    .font(.kcCallout)
                    .foregroundStyle(Palette.onBackdropText).onBackdrop()
                    .multilineTextAlignment(.center)
                    .padding(.top, 6)
                VStack(spacing: 14) {
                    if profiles.several {
                        ProfileMenu {
                            Divider()
                            Button { addingProfile = true } label: { Label(L("profile_add"), systemImage: "plus") }
                        } face: {
                            ProfileBadge(profile: profiles.active)
                        }
                        .disabled(busy)
                    }
                    if session.keyUnseen { Note(text: L("ios_secret_key_unseen")).onBackdrop() }
                    KcField(
                        label: L("master_password"),
                        text: $password,
                        secret: true,
                        error: needsSecretKey ? nil : error,
                        submitLabel: needsSecretKey ? .next : .go,
                        onSubmit: needsSecretKey ? nil : unlock
                    )
                    if needsSecretKey {
                        Note(text: L("ios_unlock_secret_key_hint")).onBackdrop()
                        KcField(
                            label: L("secret_key"),
                            text: $secretKeyText,
                            mono: true,
                            capitalization: .characters,
                            error: error,
                            submitLabel: .go,
                            onSubmit: unlock
                        )
                    }
                    PrimaryButton(title: L("unlock"), busy: busy, enabled: canUnlock, action: unlock)
                }
                .padding(.top, 32)
                if biometricReady {
                    Button {
                        error = nil
                        unlockWithBiometrics()
                    } label: {
                        Label(L("ios_unlock_with", Biometry.name), systemImage: Biometry.symbol)
                            .font(.kcButton)
                            .foregroundStyle(look.accentText)
                            .padding(.horizontal, 14).padding(.vertical, 10)
                    }
                    .buttonStyle(.plain)
                    .padding(.top, 20)
                }
                if broken {
                    QuietButton(L("report_title")) { reporting = true }
                        .padding(.top, 20)
                }
                Button {
                    resetting = true
                } label: {
                    Text(L("reset_link"))
                        .font(.kcCaption)
                        .foregroundStyle(Palette.onBackdropText).onBackdrop()
                        .multilineTextAlignment(.center)
                        .padding(.horizontal, 12).padding(.vertical, 8)
                }
                .buttonStyle(.plain)
                .padding(.top, 28)
            }
            .padding(.horizontal, 24)
            .padding(.bottom, 24)
            .readableWidth(480)
        }
        .dismissesKeyboardOnScroll()
        .keycoveScreen()
        .sheet(isPresented: $resetting) { ResetSheet() }
        .reportMail($reporting)
        .sheet(isPresented: $addingProfile) {
            ProfileNameSheet(title: L("profile_add"), button: L("profile_add")) { name in
                profiles.addAndOpen(name)
            }
        }
        .onAppear {
            storedKey = Keys.secretKey()
            vaultNeedsKey = KeycoveCore.vaultNeedsSecretKey()
            biometricReady = Biometric.canUnlock()
            if biometricReady { unlockWithBiometrics() }
        }
        .onChangeCompat(of: phase) { old, new in
            if new == .background {
                wasInBackground = true
                // Half typed: whoever picks the phone up next must not find it here.
                password = ""
                secretKeyText = ""
            }
            // Back from the background, not from the system prompt: ask again.
            if new == .active, old != .active, wasInBackground {
                wasInBackground = false
                storedKey = Keys.secretKey()
                vaultNeedsKey = KeycoveCore.vaultNeedsSecretKey()
                biometricReady = Biometric.canUnlock()
                if biometricReady { unlockWithBiometrics() }
            }
        }
        .onChangeCompat(of: password) { _, _ in error = nil }
    }

    private func unlockWithBiometrics() {
        guard !prompting, !busy else { return }
        // The system prompt can't show while the app isn't active; ask on return.
        guard UIApplication.shared.applicationState == .active else {
            wasInBackground = true
            return
        }
        prompting = true
        // A profile switched to meanwhile shows its own lock screen, which asks for itself.
        let profile = Shared.profileId
        let mark = session.closings
        Task { @MainActor in
            // Let the screen reach the window before the prompt covers it.
            try? await Task.sleep(nanoseconds: 250_000_000)
            guard UIApplication.shared.applicationState != .background else {
                prompting = false
                wasInBackground = true
                return
            }
            guard !ProfileList.shared.switching, Shared.profileId == profile else {
                prompting = false
                return
            }
            let outcome = await Biometric.unlock()
            prompting = false
            switch outcome {
            case .unlocked:
                session.opened(since: mark)
            case .fallback(let message):
                if let message { error = message }
            }
        }
    }

    private func unlock() {
        guard canUnlock, !busy else { return }
        let mark = session.closings
        if !vaultNeedsKey {
            busy = true
            let secret = Data(password.utf8)
            Task { @MainActor in
                do {
                    try await session.work { try KeycoveCore.unlockPasswordOnly(password: secret) }
                    password = ""
                    if session.opened(since: mark) { session.askingBiometric = Biometric.passwordGiven() }
                } catch {
                    self.error = describe(error)
                    broken = (error as? KeycoveError)?.isWrongCredentials != true
                }
                busy = false
            }
            return
        }
        let key: String
        if let storedKey {
            key = storedKey
        } else if let typed = KeycoveCore.normalizeSecretKey(text: secretKeyText) {
            key = typed
        } else {
            error = L("bad_secret_key")
            return
        }
        busy = true
        let secret = Data(password.utf8)
        Task { @MainActor in
            do {
                try await session.work { try KeycoveCore.unlock(password: secret, secretKey: key) }
                if storedKey == nil { Keys.saveSecretKey(key) }
                password = ""
                if session.opened(since: mark) { session.askingBiometric = Biometric.passwordGiven() }
            } catch {
                self.error = describe(error)
                broken = (error as? KeycoveError)?.isWrongCredentials != true
            }
            busy = false
        }
    }
}

/// Deletes the vault on this device after typing the confirmation word. Other devices keep theirs.
struct ResetSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var typed = ""

    private var word: String { L("reset_word") }
    /// Turkish keyboards uppercase "sil" with a dotted capital I: compare with locale rules too.
    private var ready: Bool {
        let text = typed.trimmingCharacters(in: .whitespaces)
        return text.caseInsensitiveCompare(word) == .orderedSame
            || text.compare(word, options: [.caseInsensitive], range: nil, locale: Locale.current) == .orderedSame
    }

    var body: some View {
        StackNavigation {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    Text(L("reset_warning")).font(.kcCallout).foregroundStyle(Palette.onBackdropText).onBackdrop()
                    Text(L("reset_type", word)).font(.kcCallout).foregroundStyle(Palette.text).onBackdrop()
                    KcField(label: word, text: $typed, capitalization: .characters, submitLabel: .done)
                    PrimaryButton(title: L("reset"), enabled: ready) {
                        guard ready else { return }
                        dismiss()
                        removeVaultFromDevice()
                    }
                    QuietButton(L("cancel"), color: Palette.dim) { dismiss() }
                        .frame(maxWidth: .infinity)
                }
                .padding(20)
            }
            .navigationTitle(L("reset_q"))
            .navigationBarTitleDisplayMode(.inline)
            .keycoveScreen()
        }
        .sheetLook([.medium, .large], background: Palette.background)
        .preferredColorScheme(Palette.scheme)
    }
}
