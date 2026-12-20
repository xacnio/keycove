import Foundation
import LocalAuthentication
import Security
import KeycoveCore

/// The protected section's own key on this device: sealed in the Keychain for Face ID / Touch ID unlock, a
/// separate item from the vault's (`Keys`), with the same rules: sealing needs no prompt, opening asks for the
/// current biometrics, and the system destroys it when the enrolled faces or fingers change. Each profile has its own
/// (`Shared.scoped`), as each has its own section.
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

    /// Whether the person turned biometric unlock on for the section (kept across a stale key).
    static var wanted: Bool {
        get { defaults.bool(forKey: wantedKey) }
        set {
            defaults.set(newValue, forKey: wantedKey)
            if !newValue { clear() }
        }
    }

    /// Whether a sealed section key for this vault is waiting behind the biometric check (never prompts).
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

    /// Seals `key` for biometric unlock, without asking the person.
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

    /// Reads the section key behind the biometric check: shows the system prompt and blocks until it is
    /// answered, so call it off the main thread.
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
            clear()
            throw BiometricFailure.changed
        case errSecAuthFailed:
            throw BiometricFailure.lockedOut
        default:
            throw BiometricFailure.other((SecCopyErrorMessageString(status, nil) as String?) ?? "Keychain error \(status)")
        }
    }

    /// Forgets the sealed key (the wish to use biometrics stays).
    static func clear() {
        SecItemDelete(base() as CFDictionary)
        defaults.removeObject(forKey: vaultKey)
    }

    /// Everything of a profile being removed (never the one in use).
    static func forget(profile id: String) {
        SecItemDelete(base(Shared.scoped("section_key.biometric", profile: id)) as CFDictionary)
        defaults.removeObject(forKey: Shared.scoped("section_biometric", profile: id))
        defaults.removeObject(forKey: Shared.scoped("section_biometric_vault", profile: id))
    }

    /// Seals the open section's key for biometric unlock, when the person wants that and the device can.
    static func arm() throws {
        guard wanted, Biometry.available, let id = KeycoveCore.vaultId(), let key = try KeycoveCore.sectionKey() else { return }
        try seal(key, vaultId: id)
    }
}

/// The protected section's lock on this device: the timer that locks the open section again after a while.
@MainActor
final class SectionLock: ObservableObject {
    static let shared = SectionLock()

    /// Goes up whenever the section was locked here, for screens showing its state.
    @Published private(set) var changes = 0
    private var task: Task<Void, Never>?
    /// When the section was last used.
    private var usedAt = Date()

    private init() {}

    /// The choices offered, from the core (0, "with the vault", first).
    nonisolated static let choices = Session.settingChoices.sectionLockChoices.map { Int($0) }

    /// Minutes the open section stays open without use; 0 locks it only with the vault. The default is the core's.
    var minutes: Int {
        get { Shared.defaults.object(forKey: "section_lock_minutes") as? Int ?? Int(Session.settingChoices.sectionLockMinutes) }
        set {
            Shared.defaults.set(newValue, forKey: "section_lock_minutes")
            objectWillChange.send()
            touch()
        }
    }

    /// The section was used: its lock timer starts again.
    func touch() {
        task?.cancel()
        usedAt = Date()
        let minutes = self.minutes
        guard minutes > 0 else { return }
        let limit = UInt64(minutes) * 60
        task = Task { [weak self] in
            var wait = limit
            while true {
                try? await Task.sleep(nanoseconds: wait * 1_000_000_000)
                guard !Task.isCancelled, let self else { return }
                // The core decides (the same rule on every app); a clock that moved waits for the rest.
                let unused = UInt64(max(0, Date().timeIntervalSince(self.usedAt)))
                if KeycoveCore.sectionLockDue(minutes: UInt32(clamping: minutes), unusedSeconds: unused) {
                    self.lockNow()
                    return
                }
                wait = max(1, limit - min(unused, limit))
            }
        }
    }

    func lockNow() {
        task?.cancel()
        do {
            if try KeycoveCore.sectionState() == "open" {
                try KeycoveCore.lockSection()
                Session.shared.reload(quiet: true)
            }
        } catch {
            // The vault itself is locked: so is the section.
        }
        changes += 1
    }
}
