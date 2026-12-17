import Foundation
import Security

/// What the cloud sync remembers between launches: the Google refresh token in the Keychain (this device
/// only, never in a backup), everything else in the shared defaults (none of it is secret: an account
/// address, file ids and times, a fingerprint).
enum SyncKeys {
    private static let refreshAccount = "google_refresh_token"
    private static var defaults: UserDefaults { Shared.defaults }

    // MARK: Refresh token

    private static func base() -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: Shared.keychainService,
            kSecAttrAccount as String: refreshAccount,
        ]
    }

    static func saveRefreshToken(_ token: String) {
        var query = base()
        SecItemDelete(query as CFDictionary)
        query[kSecValueData as String] = Data(token.utf8)
        query[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        SecItemAdd(query as CFDictionary, nil)
    }

    static func refreshToken() -> String? {
        var query = base()
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess, let data = result as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    static func clearRefreshToken() {
        SecItemDelete(base() as CFDictionary)
    }

    // MARK: Plain state

    static var connected: Bool {
        get { defaults.bool(forKey: "drive_connected") }
        set { defaults.set(newValue, forKey: "drive_connected") }
    }

    static var email: String {
        get { defaults.string(forKey: "drive_email") ?? "" }
        set { defaults.set(newValue, forKey: "drive_email") }
    }

    /// Milliseconds since 1970; 0 = never.
    static var lastSync: Int64 {
        get { Int64(defaults.object(forKey: "drive_last_sync") as? Int ?? 0) }
        set { defaults.set(Int(newValue), forKey: "drive_last_sync") }
    }

    /// The fingerprint of the snapshot last uploaded.
    static var uploaded: String? {
        get { defaults.string(forKey: "drive_uploaded") }
        set { set(newValue, "drive_uploaded") }
    }

    /// Drive file id → its modified time when last merged.
    static var seen: [String: String] {
        get {
            guard let text = defaults.string(forKey: "drive_seen"), let data = text.data(using: .utf8),
                  let map = try? JSONSerialization.jsonObject(with: data) as? [String: String] else { return [:] }
            return map
        }
        set {
            let data = (try? JSONSerialization.data(withJSONObject: newValue, options: [.sortedKeys])) ?? Data("{}".utf8)
            defaults.set(String(data: data, encoding: .utf8), forKey: "drive_seen")
        }
    }

    static var lookSeen: String? {
        get { defaults.string(forKey: "look_seen") }
        set { set(newValue, "look_seen") }
    }

    static var lookRemoteChangedAt: Int64 {
        get { Int64(defaults.object(forKey: "look_remote_changed_at") as? Int ?? -1) }
        set { defaults.set(Int(newValue), forKey: "look_remote_changed_at") }
    }

    static var lookRemoteSha: String? {
        get { defaults.string(forKey: "look_remote_sha") }
        set { set(newValue, "look_remote_sha") }
    }

    /// The other device's look file, as `Look.toRemoteJson` wrote it.
    static var lookRemote: String? {
        get { defaults.string(forKey: "look_remote") }
        set { set(newValue, "look_remote") }
    }

    private static func set(_ value: String?, _ key: String) {
        if let value { defaults.set(value, forKey: key) } else { defaults.removeObject(forKey: key) }
    }

    /// Forget what was seen and uploaded (a new account, or another vault took this one's place).
    static func forgetProgress() {
        for key in ["drive_seen", "drive_uploaded", "look_seen", "look_remote_changed_at", "look_remote_sha", "look_remote"] {
            defaults.removeObject(forKey: key)
        }
    }

    /// Everything, on disconnect.
    static func forgetAll() {
        forgetProgress()
        for key in ["drive_connected", "drive_email", "drive_last_sync"] { defaults.removeObject(forKey: key) }
        clearRefreshToken()
    }
}
