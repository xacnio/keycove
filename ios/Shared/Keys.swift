import Foundation
import LocalAuthentication
import Security

/// Face ID / Touch ID on this device.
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

    /// The SF Symbol for the unlock button.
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
    /// The person dismissed the prompt (or chose the password).
    case cancelled
    /// The enrolled faces or fingers changed: the sealed key is gone.
    case changed
    case lockedOut
    case other(String)
}

/// What stays on the phone between unlocks, in the Keychain (this device only, never in a backup):
///
/// * the Secret Key, so only the master password needs typing;
/// * for Face ID / Touch ID, the vault key, behind an access control that asks for the current
///   biometrics when it is read. It is sealed silently after a password unlock (adding needs no
///   prompt) and is destroyed by the system when the set of enrolled faces or fingers changes.
///
/// Both the app and its AutoFill extension read them (same Keychain access group). Each profile has its own
/// (`Shared.scoped`): the first keeps the names they always had.
enum Keys {
    private static var secretAccount: String { Shared.scoped("secret_key") }
    private static var biometricAccount: String { Shared.scoped("vault_key.biometric") }
    private static var graceAccount: String { Shared.scoped("vault_key.autofill_grace") }
    /// The id of the vault the biometric key opens, in the shared settings.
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

    /// Forgets the stored Secret Key (e.g. after switching to a password-only vault).
    static func clearSecretKey() {
        SecItemDelete(base(secretAccount) as CFDictionary)
    }

    // MARK: Biometric unlock

    /// Whether Face ID / Touch ID unlock is set up for the vault with this id (never prompts).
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

    /// Seals `vaultKey` for biometric unlock, without asking the person.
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

    /// Reads the vault key behind the biometric check: shows the system prompt and blocks until it is
    /// answered, so call it off the main thread.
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

    // MARK: AutoFill grace

    /// Keeps the vault key for the AutoFill extension's next fills until `until`. The system starts a new extension
    /// process for each fill, so the open vault can't simply stay in memory. Readable only while the iPhone is
    /// unlocked, never leaves it, and is thrown away when read after the deadline.
    static func saveGrace(vaultKey: Data, until: Date) {
        clearGrace()
        var stamp = until.timeIntervalSince1970.bitPattern.bigEndian
        var data = Data(bytes: &stamp, count: MemoryLayout<UInt64>.size)
        data.append(vaultKey)
        var query = base(graceAccount)
        query[kSecValueData as String] = data
        query[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        SecItemAdd(query as CFDictionary, nil)
    }

    /// The kept vault key while its deadline hasn't passed (never prompts).
    static func graceKey() -> Data? {
        var query = base(graceAccount)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess,
              let data = result as? Data, data.count > MemoryLayout<UInt64>.size else { return nil }
        let raw = data.prefix(MemoryLayout<UInt64>.size).reduce(UInt64(0)) { $0 << 8 | UInt64($1) }
        let until = Date(timeIntervalSince1970: Double(bitPattern: raw))
        // A deadline far ahead means the clock was turned back or the item is not ours: don't trust it either.
        guard until > Date(), until.timeIntervalSinceNow < 600 else {
            clearGrace()
            return nil
        }
        return Data(data.dropFirst(MemoryLayout<UInt64>.size))
    }

    static func clearGrace() {
        SecItemDelete(base(graceAccount) as CFDictionary)
    }

    /// Everything, when the vault is removed from the phone.
    static func clearAll() {
        clearGrace()
        clearBiometric()
        SecItemDelete(base(secretAccount) as CFDictionary)
    }

    /// Everything of a profile being removed (never the one in use): its Secret Key, Face ID key and AutoFill grace.
    static func forget(profile id: String) {
        for name in ["secret_key", "vault_key.biometric", "vault_key.autofill_grace"] {
            SecItemDelete(base(Shared.scoped(name, profile: id)) as CFDictionary)
        }
        defaults.removeObject(forKey: Shared.scoped("biometric_vault", profile: id))
    }

    private static func message(for status: OSStatus) -> String {
        (SecCopyErrorMessageString(status, nil) as String?) ?? "Keychain error \(status)"
    }
}
