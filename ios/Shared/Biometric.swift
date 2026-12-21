// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation
import KeycoveCore

enum BiometricOutcome {
    case unlocked
    /// nil after "use password" or cancel; a message after an error (lockout, biometry changed).
    case fallback(String?)
}

/// On by default where available: the vault key is sealed silently after each password unlock.
enum Biometric {
    private static let enabledKey = "biometric_unlock_enabled"

    /// Shared with AutoFill via the App Group. Off removes the sealed key; on reseals it at once
    /// if the vault is open.
    static var enabled: Bool {
        get { Shared.defaults.object(forKey: enabledKey) as? Bool ?? true }
        set {
            Shared.defaults.set(newValue, forKey: enabledKey)
            if newValue { enroll() } else { Keys.clearBiometric() }
        }
    }

    static func canUnlock() -> Bool {
        enabled && Biometry.available && Keys.hasBiometric(KeycoveCore.vaultId())
    }

    /// No-op if the device can't or it's already set up.
    static func enroll() {
        guard enabled, KeycoveCore.isUnlocked(), Biometry.available, let id = KeycoveCore.vaultId(), !Keys.hasBiometric(id) else { return }
        Task.detached(priority: .utility) {
            do {
                if KeycoveCore.isUnlocked(), !Keys.hasBiometric(id) {
                    try Keys.sealBiometric(vaultKey: try KeycoveCore.vaultKey(), vaultId: id)
                }
            } catch {
                // Stays on the password; the next unlock retries.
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
            return .fallback(message)
        } catch let error as KeycoveError {
            // Stale key: ask for the password and seal a new one.
            Keys.clearBiometric()
            return .fallback(error.text)
        } catch {
            Keys.clearBiometric()
            return .fallback(L("biometric_changed"))
        }
    }
}
