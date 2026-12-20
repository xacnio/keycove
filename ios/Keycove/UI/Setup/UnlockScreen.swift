import SwiftUI
import UIKit
import KeycoveCore

/// Deletes the vault from this iPhone (the master password or Secret Key is lost, or the person asks):
/// stops syncing, removes the vault file and its keys, and starts over from setup. Other devices and Drive keep theirs.
@MainActor
func removeVaultFromDevice() {
    CloudSync.shared.disconnect()
    try? KeycoveCore.deleteVault()
    Keys.clearAll()
    // The protected section's Face ID key goes with the vault.
    SectionKeys.clear()
    SpotlightIndex.clear()
    // This profile holds no vault now: the other profiles' sync no longer keeps its old one alongside.
    ProfileList.shared.forgetVault()
    Session.shared.refresh()
}

/// The lock screen. Offers Face ID / Touch ID right away when it is set up, and again each time the app
/// comes back from the background.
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
    @State private var prompting = false
    @State private var wasInBackground = false
    @State private var biometricReady = false
    @State private var storedKey: String?
    /// Whether the vault on this phone is protected by a Secret Key at all (false for a password-only vault).
    @State private var vaultNeedsKey = true

    // Ask for the Secret Key only when the vault uses one and it is not already kept on this phone.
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
                    // Which vault this unlocks, with more than one profile; a tap switches or adds one.
                    if profiles.several {
                        ProfileMenu {
                            Divider()
                            Button { addingProfile = true } label: { Label(L("profile_add"), systemImage: "plus") }
                        } face: {
                            ProfileBadge(profile: profiles.active)
                        }
                    }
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
            if new == .background { wasInBackground = true }
            // Back from the background (not from the system's own prompt): ask for the face again.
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
        // The vault locks as the app goes to the background, and this screen appears then: the system's prompt can't
        // be shown to an app that is not in front. Ask again when it comes back.
        guard UIApplication.shared.applicationState == .active else {
            wasInBackground = true
            return
        }
        prompting = true
        // The profile this screen unlocks: one switched to meanwhile (the icon's menu can ask as the app comes back) shows
        // its own lock screen, which asks for itself.
        let profile = Shared.profileId
        Task { @MainActor in
            // A moment for the screen to be in the window before the system's prompt covers it.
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
                session.refresh()
            case .fallback(let message):
                if let message { error = message }
            }
        }
    }

    private func unlock() {
        guard canUnlock, !busy else { return }
        // A password-only vault opens with the password alone, no Secret Key.
        if !vaultNeedsKey {
            busy = true
            let secret = Data(password.utf8)
            Task { @MainActor in
                do {
                    try await session.work { try KeycoveCore.unlockPasswordOnly(password: secret) }
                    password = ""
                    session.refresh()
                } catch {
                    self.error = describe(error)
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
                session.refresh()
            } catch {
                self.error = describe(error)
            }
            busy = false
        }
    }
}

/// Forgot the master password or the Secret Key: deletes Keycove's vault on this iPhone (after typing the
/// confirmation word) and starts over from setup. Other devices and Drive keep theirs.
struct ResetSheet: View {
    @Environment(\.dismiss) private var dismiss
    @State private var typed = ""

    private var word: String { L("reset_word") }
    /// Typed in capitals on a Turkish keyboard, "sil" arrives as "SİL": compare with the device's language rules too.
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
