// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation
import KeycoveCore

enum BiometricOutcome {
    case unlocked
    /// nil after "use password" or cancel; a message after an error (lockout, biometry changed).
    case fallback(String?)
}

/// Per profile, on by default where available. The vault key is sealed only right after the master
/// password was given: whoever knows the iPhone's passcode can add a face or a finger, which must not be
/// enough to open the vault.
enum Biometric {
    private static let name = "biometric_unlock_enabled"
    private static var enabledKey: String { Shared.scoped(name) }
    /// Set once the choice, app-wide before, was copied to each profile.
    private static let scopedKey = "biometric_unlock_scoped"

    /// Shared with AutoFill via the App Group. Off removes the sealed key; on seals it if the vault is
    /// open, so ask for the master password first.
    static var enabled: Bool {
        get {
            let defaults = Shared.defaults
            if let own = defaults.object(forKey: enabledKey) as? Bool { return own }
            return defaults.bool(forKey: scopedKey) ? true : defaults.object(forKey: name) as? Bool ?? true
        }
        set {
            Shared.defaults.set(newValue, forKey: enabledKey)
            if newValue { seal() } else { Keys.clearBiometric() }
        }
    }

    /// Off meant off for all, but only the open profile's key was removed.
    static func giveEachProfileItsOwn(_ profiles: [String]) {
        let defaults = Shared.defaults
        guard !defaults.bool(forKey: scopedKey) else { return }
        let was = defaults.object(forKey: name) as? Bool ?? true
        for id in profiles {
            defaults.set(was, forKey: Shared.scoped(name, profile: id))
            if !was { Keys.clearBiometric(profile: id) }
        }
        defaults.set(true, forKey: scopedKey)
    }

    static func forget(profile id: String) {
        Shared.defaults.removeObject(forKey: Shared.scoped(name, profile: id))
    }

    static func canUnlock() -> Bool {
        enabled && Biometry.available && Keys.hasBiometric(KeycoveCore.vaultId())
    }

    /// The vault was just opened with its master password, or made (`fresh`). True: nothing is sealed for
    /// the faces and fingers now on the iPhone, so ask before accepting them.
    static func passwordGiven(fresh: Bool = false) -> Bool {
        guard !StoreDemo.active, enabled, KeycoveCore.isUnlocked(), Biometry.available, !Keys.hasBiometric(KeycoveCore.vaultId()) else { return false }
        if fresh { seal() }
        return !fresh
    }

    private static func seal() {
        guard enabled, KeycoveCore.isUnlocked(), Biometry.available, let id = KeycoveCore.vaultId() else { return }
        Task.detached(priority: .utility) {
            do {
                if enabled, KeycoveCore.isUnlocked(), KeycoveCore.vaultId() == id {
                    try Keys.sealBiometric(vaultKey: try KeycoveCore.vaultKey(), vaultId: id)
                    // Switched off while sealing: nothing may stay behind.
                    if !enabled { Keys.clearBiometric() }
                }
            } catch {
                Problems.note("biometric", "seal", error)
                // The next master password asks again.
            }
        }
    }

    static func unlock() async -> BiometricOutcome {
        do {
            let key = try await Task.detached(priority: .userInitiated) {
                try Keys.openBiometric(reason: L("unlock_keycove"))
            }.value
            try await Task.detached(priority: .userInitiated) { try KeycoveCore.unlockWithKey(key: key) }.value
            return .unlocked
        } catch BiometricFailure.cancelled {
            return .fallback(nil)
        } catch BiometricFailure.changed {
            return .fallback(L("biometric_changed"))
        } catch BiometricFailure.lockedOut {
            return .fallback(L("biometric_lockout"))
        } catch BiometricFailure.other(let message) {
            Problems.note("biometric", "unlock", code: "other")
            return .fallback(message)
        } catch let error as KeycoveError {
            // Stale key: ask for the password.
            Keys.clearBiometric()
            return .fallback(error.text)
        } catch {
            Problems.note("biometric", "unlock", error)
            Keys.clearBiometric()
            return .fallback(L("biometric_changed"))
        }
    }
}
