import Foundation
import KeycoveCore

enum BiometricOutcome {
    case unlocked
    /// The person goes on with the master password: nil after "use password" or cancel, a message
    /// after an error (too many tries, the faces or fingers changed).
    case fallback(String?)
}

/// Face ID / Touch ID unlock, for the app and the AutoFill extension. On by default where the device has
/// it: the vault key is sealed silently after each master-password unlock. Settings can switch it off.
enum Biometric {
    private static let enabledKey = "biometric_unlock_enabled"

    /// The person's choice in Settings (shared with the AutoFill extension through the App Group).
    /// Off removes the sealed key, so only the master password opens the vault; on seals it again
    /// right away when the vault is open.
    static var enabled: Bool {
        get { Shared.defaults.object(forKey: enabledKey) as? Bool ?? true }
        set {
            Shared.defaults.set(newValue, forKey: enabledKey)
            if newValue { enroll() } else { Keys.clearBiometric() }
        }
    }

    /// Whether the lock screen can offer it for this vault.
    static func canUnlock() -> Bool {
        enabled && Biometry.available && Keys.hasBiometric(KeycoveCore.vaultId())
    }

    /// Sets biometric unlock up for the open vault, if the device can and it is not yet.
    static func enroll() {
        guard enabled, KeycoveCore.isUnlocked(), Biometry.available, let id = KeycoveCore.vaultId(), !Keys.hasBiometric(id) else { return }
        Task.detached(priority: .utility) {
            do {
                if KeycoveCore.isUnlocked(), !Keys.hasBiometric(id) {
                    try Keys.sealBiometric(vaultKey: try KeycoveCore.vaultKey(), vaultId: id)
                }
            } catch {
                // Stays on the master password; the next unlock tries again.
            }
        }
    }

    /// Prompts and unlocks the vault.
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
            // A stale key: ask for the password and seal a new one.
            Keys.clearBiometric()
            return .fallback(error.text)
        } catch {
            Keys.clearBiometric()
            return .fallback(L("biometric_changed"))
        }
    }
}
