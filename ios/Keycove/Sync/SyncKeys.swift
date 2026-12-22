// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation
import Security
import KeycoveCore

/// Sync state across launches: Google refresh token in the Keychain (this device only, no backup),
/// the rest (not secret) in shared defaults, per profile via `Shared.scoped`.
enum SyncKeys {
    private static var refreshAccount: String { Shared.scoped("google_refresh_token") }
    private static var defaults: UserDefaults { Shared.defaults }

    // MARK: Refresh token

    private static func base(_ account: String? = nil) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: Shared.keychainService,
            kSecAttrAccount as String: account ?? refreshAccount,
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

    static var provider: CloudProvider? {
        get { defaults.string(forKey: Shared.scoped("sync_with")).flatMap(CloudProvider.init(rawValue:)) }
        set { set(newValue?.rawValue, Shared.scoped("sync_with"), in: defaults) }
    }

    static var account: String {
        get { defaults.string(forKey: Shared.scoped("sync_account")) ?? "" }
        set { set(newValue.isEmpty ? nil : newValue, Shared.scoped("sync_account"), in: defaults) }
    }

    /// `SyncEngine.state()`, written from the sync thread after every engine call.
    static var state: Data? {
        get { defaults.data(forKey: Shared.scoped("sync_state")) }
        set {
            let key = Shared.scoped("sync_state")
            if let newValue { defaults.set(newValue, forKey: key) } else { defaults.removeObject(forKey: key) }
        }
    }

    /// Which iCloud account this profile syncs with (`CloudKitStore.userHash`).
    static var icloudUser: String? {
        get { defaults.string(forKey: Shared.scoped("sync_icloud_user")) }
        set { set(newValue, Shared.scoped("sync_icloud_user"), in: defaults) }
    }

    static func forget(profile id: String) {
        SecItemDelete(base(Shared.scoped("google_refresh_token", profile: id)) as CFDictionary)
        for key in ["sync_with", "sync_account", "sync_state", "sync_icloud_user"] {
            defaults.removeObject(forKey: Shared.scoped(key, profile: id))
        }
    }

    private static func set(_ value: String?, _ key: String, in defaults: UserDefaults) {
        if let value { defaults.set(value, forKey: key) } else { defaults.removeObject(forKey: key) }
    }

    // MARK: Before the shared engine

    /// Pre-Rust prefs (`LegacySyncPrefs`) and related keys.
    static let legacyKeys = [
        "sync_provider", "drive_connected", "drive_email", "drive_seen", "drive_uploaded", "drive_last_sync",
        "look_seen", "look_remote", "look_remote_changed_at", "look_remote_sha",
    ]

    /// One-time: converts legacy prefs into engine state so a synced device resumes in place, then deletes
    /// them. They were the first profile's, so they go to its plain keys.
    static func migrate(_ defaults: UserDefaults = Shared.defaults) {
        guard legacyKeys.contains(where: { defaults.object(forKey: $0) != nil }) else { return }
        // Legacy: `drive_connected` meant Google Drive.
        let provider = defaults.string(forKey: "sync_provider") ?? (defaults.bool(forKey: "drive_connected") ? "google" : nil)
        if let provider, let chosen = CloudProvider(rawValue: provider), defaults.string(forKey: "sync_with") == nil {
            func number(_ key: String) -> Int64? { (defaults.object(forKey: key) as? NSNumber)?.int64Value }
            let legacy = LegacySyncPrefs(
                provider: provider,
                seen: defaults.string(forKey: "drive_seen"),
                uploaded: defaults.string(forKey: "drive_uploaded"),
                lastSync: number("drive_last_sync"),
                lookSeen: defaults.string(forKey: "look_seen"),
                lookRemote: defaults.string(forKey: "look_remote"),
                lookRemoteChangedAt: number("look_remote_changed_at"),
                lookRemoteSha: defaults.string(forKey: "look_remote_sha")
            )
            defaults.set(migrateSyncState(legacy: legacy), forKey: "sync_state")
            set(chosen.rawValue, "sync_with", in: defaults)
            set(defaults.string(forKey: "drive_email").flatMap { $0.isEmpty ? nil : $0 }, "sync_account", in: defaults)
        }
        for key in legacyKeys { defaults.removeObject(forKey: key) }
    }
}
