// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation
import LocalAuthentication
import Security

enum Biometry {
    static var available: Bool {
        var error: NSError?
        return LAContext().canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &error)
    }

    static var kind: LABiometryType {
        let context = LAContext()
        var error: NSError?
        _ = context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &error)
        return context.biometryType
    }

    static var symbol: String {
        switch kind {
        case .faceID: return "faceid"
        case .opticID: return "opticid"
        default: return "touchid"
        }
    }

    static var name: String {
        switch kind {
        case .faceID: return "Face ID"
        case .opticID: return "Optic ID"
        default: return "Touch ID"
        }
    }
}

enum BiometricFailure: Error {
    /// Dismissed, or chose the password.
    case cancelled
    /// Enrolled biometrics changed: the sealed key is gone.
    case changed
    case lockedOut
    case other(String)
}

/// Keychain items, this device only, never backed up: the Secret Key, and for biometrics the vault
/// key behind current-biometry access control (sealed silently, destroyed on enrollment change).
/// Shared with AutoFill. Per profile (Shared.scoped); the first profile keeps the original names.
enum Keys {
    private static var secretAccount: String { Shared.scoped("secret_key") }
    private static var biometricAccount: String { Shared.scoped("vault_key.biometric") }
    private static var graceAccount: String { Shared.scoped("vault_key.autofill_grace") }
    /// Id of the vault the biometric key opens.
    private static var biometricVaultKey: String { Shared.scoped("biometric_vault") }
    private static var defaults: UserDefaults { Shared.defaults }

    private static func base(_ account: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: Shared.keychainService,
            kSecAttrAccount as String: account,
        ]
    }

    // MARK: Secret Key

    static func saveSecretKey(_ text: String) {
        var query = base(secretAccount)
        SecItemDelete(query as CFDictionary)
        query[kSecValueData as String] = Data(text.utf8)
        query[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        SecItemAdd(query as CFDictionary, nil)
    }

    static func secretKey() -> String? {
        var query = base(secretAccount)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess, let data = result as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    /// E.g. after switching to a password-only vault.
    static func clearSecretKey() {
        SecItemDelete(base(secretAccount) as CFDictionary)
    }

    // MARK: Biometric unlock

    /// Set up for this vault id. Never prompts.
    static func hasBiometric(_ vaultId: String?) -> Bool {
        guard let vaultId, defaults.string(forKey: biometricVaultKey) == vaultId else { return false }
        let context = LAContext()
        context.interactionNotAllowed = true
        var query = base(biometricAccount)
        query[kSecReturnAttributes as String] = true
        query[kSecUseAuthenticationContext as String] = context
        let status = SecItemCopyMatching(query as CFDictionary, nil)
        return status == errSecSuccess || status == errSecInteractionNotAllowed
    }

    /// Sealing needs no prompt.
    static func sealBiometric(vaultKey: Data, vaultId: String) throws {
        clearBiometricItem()
        var failure: Unmanaged<CFError>?
        guard let access = SecAccessControlCreateWithFlags(
            nil, kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly, .biometryCurrentSet, &failure
        ) else {
            throw BiometricFailure.other(failure?.takeRetainedValue().localizedDescription ?? "")
        }
        var query = base(biometricAccount)
        query[kSecAttrAccessControl as String] = access
        query[kSecValueData as String] = vaultKey
        let status = SecItemAdd(query as CFDictionary, nil)
        guard status == errSecSuccess else { throw BiometricFailure.other(message(for: status)) }
        defaults.set(vaultId, forKey: biometricVaultKey)
    }

    /// Shows the system prompt and blocks until answered: call off the main thread.
    static func openBiometric(reason: String) throws -> Data {
        let context = LAContext()
        context.localizedReason = reason
        context.localizedCancelTitle = L("use_password")
        var query = base(biometricAccount)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        query[kSecUseAuthenticationContext as String] = context
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        switch status {
        case errSecSuccess:
            if let data = result as? Data { return data }
            throw BiometricFailure.changed
        case errSecUserCanceled:
            throw BiometricFailure.cancelled
        case errSecItemNotFound:
            clearBiometric()
            throw BiometricFailure.changed
        case errSecAuthFailed:
            throw BiometricFailure.lockedOut
        default:
            throw BiometricFailure.other(message(for: status))
        }
    }

    private static func clearBiometricItem() {
        SecItemDelete(base(biometricAccount) as CFDictionary)
    }

    static func clearBiometric() {
        clearBiometricItem()
        defaults.removeObject(forKey: biometricVaultKey)
    }

    static func clearBiometric(profile id: String) {
        SecItemDelete(base(Shared.scoped("vault_key.biometric", profile: id)) as CFDictionary)
        defaults.removeObject(forKey: Shared.scoped("biometric_vault", profile: id))
    }

    // MARK: AutoFill grace

    /// What the grace item holds. Its limit counts on time since the phone started, which nobody can set
    /// back; the date must agree too, for a phone that doesn't tell its starts apart.
    struct Grace: Codable, Equatable {
        var boot: String
        var from: UInt64
        var date: Date
        var seconds: UInt64
        var key: Data

        func valid(boot: String, now: UInt64, date today: Date) -> Bool {
            guard boot == self.boot, now >= from, now - from < seconds * 1_000_000_000 else { return false }
            let passed = today.timeIntervalSince(date)
            return passed >= -1 && passed < Double(seconds) + 1
        }
    }

    /// Each fill is a new extension process, so the key can't stay in memory. Readable only while
    /// unlocked, this device only, discarded when read past the deadline.
    static func saveGrace(vaultKey: Data, seconds: UInt64) {
        clearGrace()
        let grace = Grace(boot: Elapsed.boot, from: Elapsed.nanoseconds, date: Date(), seconds: seconds, key: vaultKey)
        guard let data = try? PropertyListEncoder().encode(grace) else { return }
        var query = base(graceAccount)
        query[kSecValueData as String] = data
        query[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        SecItemAdd(query as CFDictionary, nil)
    }

    /// Nil past the deadline. Never prompts.
    static func graceKey() -> Data? {
        var query = base(graceAccount)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess, let data = result as? Data else { return nil }
        guard let grace = try? PropertyListDecoder().decode(Grace.self, from: data),
              grace.valid(boot: Elapsed.boot, now: Elapsed.nanoseconds, date: Date()) else {
            clearGrace()
            return nil
        }
        return grace.key
    }

    /// Nothing runs when the minute ends, so the app and the extension each clear what is over.
    static func dropExpiredGrace() {
        _ = graceKey()
    }

    static func clearGrace() {
        SecItemDelete(base(graceAccount) as CFDictionary)
    }

    /// When the vault is removed from the phone.
    static func clearAll() {
        clearGrace()
        clearBiometric()
        SecItemDelete(base(secretAccount) as CFDictionary)
    }

    /// For a profile being removed (never the active one).
    static func forget(profile id: String) {
        for name in ["secret_key", "vault_key.biometric", "vault_key.autofill_grace"] {
            SecItemDelete(base(Shared.scoped(name, profile: id)) as CFDictionary)
        }
        defaults.removeObject(forKey: Shared.scoped("biometric_vault", profile: id))
        Biometric.forget(profile: id)
    }

    private static func message(for status: OSStatus) -> String {
        (SecCopyErrorMessageString(status, nil) as String?) ?? "Keychain error \(status)"
    }
}
