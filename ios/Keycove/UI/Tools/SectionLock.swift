// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation
import LocalAuthentication
import Security
import KeycoveCore

/// Section key in the Keychain for biometric unlock, separate from the vault's. Sealing needs no
/// prompt; opening needs current biometrics; enrollment changes destroy it. Per profile.
enum SectionKeys {
    private static var account: String { Shared.scoped("section_key.biometric") }
    private static var wantedKey: String { Shared.scoped("section_biometric") }
    private static var vaultKey: String { Shared.scoped("section_biometric_vault") }
    private static var defaults: UserDefaults { Shared.defaults }

    private static func base(_ account: String? = nil) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: Shared.keychainService,
            kSecAttrAccount as String: account ?? Self.account,
        ]
    }

    /// The user's choice. New faces or fingers turn it off.
    static var wanted: Bool {
        get { defaults.bool(forKey: wantedKey) }
        set {
            defaults.set(newValue, forKey: wantedKey)
            if !newValue { clear() }
        }
    }

    /// Whether a sealed key for this vault exists. Never prompts.
    static func ready(_ vaultId: String?) -> Bool {
        guard wanted, let vaultId, defaults.string(forKey: vaultKey) == vaultId else { return false }
        let context = LAContext()
        context.interactionNotAllowed = true
        var query = base()
        query[kSecReturnAttributes as String] = true
        query[kSecUseAuthenticationContext as String] = context
        let status = SecItemCopyMatching(query as CFDictionary, nil)
        return status == errSecSuccess || status == errSecInteractionNotAllowed
    }

    static func seal(_ key: Data, vaultId: String) throws {
        SecItemDelete(base() as CFDictionary)
        var failure: Unmanaged<CFError>?
        guard let access = SecAccessControlCreateWithFlags(
            nil, kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly, .biometryCurrentSet, &failure
        ) else {
            throw BiometricFailure.other(failure?.takeRetainedValue().localizedDescription ?? "")
        }
        var query = base()
        query[kSecAttrAccessControl as String] = access
        query[kSecValueData as String] = key
        let status = SecItemAdd(query as CFDictionary, nil)
        guard status == errSecSuccess else {
            throw BiometricFailure.other((SecCopyErrorMessageString(status, nil) as String?) ?? "Keychain error \(status)")
        }
        defaults.set(vaultId, forKey: vaultKey)
    }

    /// Shows the system prompt and blocks until answered: call off the main thread.
    static func open(reason: String) throws -> Data {
        let context = LAContext()
        context.localizedReason = reason
        context.localizedCancelTitle = L("tools_section_use_password")
        var query = base()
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
            wanted = false
            throw BiometricFailure.changed
        case errSecAuthFailed:
            throw BiometricFailure.lockedOut
        default:
            throw BiometricFailure.other((SecCopyErrorMessageString(status, nil) as String?) ?? "Keychain error \(status)")
        }
    }

    /// Keeps the biometric preference.
    static func clear() {
        SecItemDelete(base() as CFDictionary)
        defaults.removeObject(forKey: vaultKey)
    }

    /// For a profile being removed (never the active one).
    static func forget(profile id: String) {
        SecItemDelete(base(Shared.scoped("section_key.biometric", profile: id)) as CFDictionary)
        defaults.removeObject(forKey: Shared.scoped("section_biometric", profile: id))
        defaults.removeObject(forKey: Shared.scoped("section_biometric_vault", profile: id))
    }

    /// Only when wanted and the device supports it, and only after the master password or for the same
    /// faces and fingers.
    static func arm() throws {
        guard wanted, Biometry.available, let id = KeycoveCore.vaultId(), let key = try KeycoveCore.sectionKey() else { return }
        try seal(key, vaultId: id)
    }
}

/// Relocks the open section after inactivity.
@MainActor
final class SectionLock: ObservableObject {
    static let shared = SectionLock()

    /// Bumped on each lock, for screens showing the state.
    @Published private(set) var changes = 0
    private var task: Task<Void, Never>?
    private var usedAt = Elapsed.seconds

    private init() {}

    /// From the core; 0 ("with the vault") first.
    nonisolated static let choices = Session.settingChoices.sectionLockChoices.map { Int($0) }

    /// 0 locks only with the vault. Default from the core.
    var minutes: Int {
        get { Shared.defaults.object(forKey: Shared.scoped("section_lock_minutes")) as? Int ?? Int(Session.settingChoices.sectionLockMinutes) }
        set {
            Shared.defaults.set(newValue, forKey: Shared.scoped("section_lock_minutes"))
            objectWillChange.send()
            touch()
        }
    }

    func touch() {
        task?.cancel()
        usedAt = Elapsed.seconds
        let minutes = self.minutes
        guard minutes > 0 else { return }
        let limit = UInt64(minutes) * 60
        task = Task { [weak self] in
            var wait = limit
            while true {
                try? await Task.sleep(nanoseconds: wait * 1_000_000_000)
                guard !Task.isCancelled, let self else { return }
                // Same rule on every app, from the core.
                let unused = UInt64(max(0, Elapsed.seconds - self.usedAt))
                if KeycoveCore.sectionLockDue(minutes: UInt32(clamping: minutes), unusedSeconds: unused) {
                    self.lockNow()
                    return
                }
                wait = max(1, limit - min(unused, limit))
            }
        }
    }

    /// Back in the app, before anything shows: the timer stands still while iOS suspends it.
    func check() {
        let unused = UInt64(max(0, Elapsed.seconds - usedAt))
        if KeycoveCore.sectionLockDue(minutes: UInt32(clamping: minutes), unusedSeconds: unused) { lockNow() }
    }

    func lockNow() {
        task?.cancel()
        do {
            if try KeycoveCore.sectionState() == "open" {
                try KeycoveCore.lockSection()
                Session.shared.reload(quiet: true)
            }
        } catch {
            // The vault is locked, so is the section.
        }
        changes += 1
    }
}
