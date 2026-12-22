// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation
import KeycoveCore

/// App Group folder for the vault and settings, Keychain group for the keys. Without the
/// entitlement (no team) both fall back to the app's own folder.
enum Shared {
    static let appGroup = "group.dev.xacnio.keycove"
    /// The store demo (debug only) keeps its own Keychain items, settings and folder.
    static var keychainService: String {
        StoreDemo.active ? StoreDemo.keychainService : "dev.xacnio.keycove"
    }

    static let defaults: UserDefaults = UserDefaults(suiteName: StoreDemo.active ? StoreDemo.defaultsSuite : appGroup) ?? .standard

    static var container: URL {
        if let demo = StoreDemo.folder { return demo }
        return FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: appGroup)
            ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
    }

    /// Excluded from backups: the Secret Key is device-only, so a restored copy couldn't open.
    /// Profiles root: holds profiles.json and the first profile's vault; others live under profiles/.
    static var vaultDirectory: URL {
        var url = container.appendingPathComponent("vault", isDirectory: true)
        let fileManager = FileManager.default
        if !fileManager.fileExists(atPath: url.path) {
            try? fileManager.createDirectory(at: url, withIntermediateDirectories: true)
            var values = URLResourceValues()
            values.isExcludedFromBackup = true
            try? url.setResourceValues(values)
        }
        return url
    }

    /// en or tr: the language the Rust side uses for messages.
    static var languageCode: String {
        Locale.preferredLanguages.first.map { String($0.prefix(2)) } ?? "en"
    }

    // MARK: Profiles

    /// The first profile keeps the pre-profile Keychain and settings names.
    static let firstProfile = "default"

    /// Keychain and settings helpers read the profile from any thread.
    private static let profileLock = NSLock()
    /// Cached from profiles.json.
    private static var current: ProfileInfo?
    /// Nil before the first startVault.
    private static var started: String?

    /// The list's active one, set by the app.
    static var profile: ProfileInfo {
        profileLock.lock()
        defer { profileLock.unlock() }
        if let current { return current }
        let active = KeycoveCore.activeProfile(root: vaultDirectory.path)
        current = active
        return active
    }

    static var profileId: String { profile.id }

    /// The first profile uses the bare name; others append their id.
    static func scoped(_ name: String, profile id: String? = nil) -> String {
        let owner = id ?? profileId
        return owner == firstProfile ? name : "\(name).\(owner)"
    }

    /// Migrates the legacy plaintext never-save list (App Group defaults) into the unlocked vault once,
    /// keeping the vault's own marks, then deletes it. Blocks on the vault: call off the main thread.
    static func moveNeverSaveIntoVault() {
        let key = scoped("look_never_save")
        guard let sites = defaults.object(forKey: key) as? [String] else { return }
        if sites.isEmpty || (try? KeycoveCore.importNeverSave(sites: sites)) != nil {
            defaults.removeObject(forKey: key)
        }
    }

    /// Migrates the legacy app-wide gen_* options into the active profile once, then deletes them.
    /// Works while locked.
    static func moveGeneratorOptions() {
        let store = defaults
        guard store.object(forKey: "gen_length") != nil else { return }
        var options = KeycoveCore.generatorOptions()
        options.length = UInt32(clamping: store.integer(forKey: "gen_length"))
        options.lowercase = store.object(forKey: "gen_lower") as? Bool ?? options.lowercase
        options.uppercase = store.object(forKey: "gen_upper") as? Bool ?? options.uppercase
        options.digits = store.object(forKey: "gen_digits") as? Bool ?? options.digits
        options.symbols = store.object(forKey: "gen_symbols") as? Bool ?? options.symbols
        if let chars = store.string(forKey: "gen_symbol_chars"), !chars.isEmpty { options.symbolChars = chars }
        options.avoidAmbiguous = store.object(forKey: "gen_ambiguous") as? Bool ?? options.avoidAmbiguous
        // The core clamps them to its rules.
        guard (try? KeycoveCore.setGeneratorOptions(options: options)) != nil else { return }
        for name in ["gen_length", "gen_lower", "gen_upper", "gen_digits", "gen_symbols", "gen_symbol_chars", "gen_ambiguous"] {
            store.removeObject(forKey: name)
        }
    }

    /// Extensions call it per request: if the app switched profiles since, the open vault is locked.
    static func startVault() {
        _ = Problems.start
        let active = KeycoveCore.activeProfile(root: vaultDirectory.path)
        profileLock.lock()
        let previous = started
        current = active
        started = active.folder
        profileLock.unlock()
        guard previous != active.folder else { return }
        if previous != nil { KeycoveCore.lock() }
        KeycoveCore.start(dataDir: active.folder, language: languageCode)
    }

    /// After switchProfile; the vault is already locked.
    static func use(_ next: ProfileInfo) {
        profileLock.lock()
        current = next
        started = next.folder
        profileLock.unlock()
        KeycoveCore.start(dataDir: next.folder, language: languageCode)
    }
}
