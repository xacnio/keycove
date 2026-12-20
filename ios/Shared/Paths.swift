import Foundation
import KeycoveCore

/// What the app and its AutoFill extension share: one App Group folder for the vault file and the
/// settings, one Keychain group for the keys. Without the App Group entitlement (a build with no
/// team) both fall back to the app's own folder.
enum Shared {
    static let appGroup = "group.dev.xacnio.keycove"
    static let keychainService = "dev.xacnio.keycove"

    static let defaults: UserDefaults = UserDefaults(suiteName: appGroup) ?? .standard

    static var container: URL {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: appGroup)
            ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
    }

    /// Where `vault.keycove` lives. Kept out of device backups: the Secret Key that opens it stays on
    /// this device only (Keychain, this device only), so a restored copy could not be opened anyway.
    ///
    /// It is also the profiles' root: `profiles.json` is here, the first profile's vault is this folder itself
    /// (so an install from before profiles goes on as it was), and every other profile has its own folder
    /// under `profiles/`.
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

    /// `en` or `tr`: what the Rust side translates its messages into.
    static var languageCode: String {
        Locale.preferredLanguages.first.map { String($0.prefix(2)) } ?? "en"
    }

    // MARK: Profiles

    /// The first profile's id: its Keychain items and settings keep the names they had before profiles.
    static let firstProfile = "default"

    /// Guards the profile in use: the Keychain and settings helpers read it from any thread.
    private static let profileLock = NSLock()
    /// The profile in use, once read from `profiles.json`.
    private static var current: ProfileInfo?
    /// The folder the Rust library was last pointed at; nil before the first `startVault`.
    private static var started: String?

    /// The profile the app and its extensions open (the list's active one, set by the app).
    static var profile: ProfileInfo {
        profileLock.lock()
        defer { profileLock.unlock() }
        if let current { return current }
        let active = KeycoveCore.activeProfile(root: vaultDirectory.path)
        current = active
        return active
    }

    static var profileId: String { profile.id }

    /// A Keychain account or settings key that belongs to one profile's vault: the first profile's is the name itself,
    /// as before profiles; another's carries its id, so each profile keeps its own Secret Key, Face ID key, sync and look.
    static func scoped(_ name: String, profile id: String? = nil) -> String {
        let owner = id ?? profileId
        return owner == firstProfile ? name : "\(name).\(owner)"
    }

    /// The never-save list as it was kept before it moved into the vault: in plain text, with the look, in the App Group's
    /// defaults (for each profile). With the vault unlocked, moves it in once (sites the vault already has a mark for, even
    /// a removal, stay as they are) and deletes the plain copy. The app and both extensions call it after unlocking, so
    /// whichever opens the vault first takes the list. Blocks on the vault: call it off the main thread when it can wait.
    static func moveNeverSaveIntoVault() {
        let key = scoped("look_never_save")
        guard let sites = defaults.object(forKey: key) as? [String] else { return }
        if sites.isEmpty || (try? KeycoveCore.importNeverSave(sites: sites)) != nil {
            defaults.removeObject(forKey: key)
        }
    }

    /// The password generator's choices as they were kept before the core kept them for each profile
    /// (`generatorOptions()`): the App Group's `gen_*` keys, one set for the whole app. Moves them into the profile in use
    /// once, then deletes them. Works with the vault locked.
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
        // The core keeps them within its rules (the length in range, at least one kind of character).
        guard (try? KeycoveCore.setGeneratorOptions(options: options)) != nil else { return }
        for name in ["gen_length", "gen_lower", "gen_upper", "gen_digits", "gen_symbols", "gen_symbol_chars", "gen_ambiguous"] {
            store.removeObject(forKey: name)
        }
    }

    /// Tells the Rust vault where the active profile lives, in the app and in the extensions. The extensions call it for each
    /// request: when the app has switched profiles since, the vault open here is locked and the library follows.
    static func startVault() {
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

    /// Points the library at `next`, a profile the app just made active (`switchProfile`); the vault is locked already.
    static func use(_ next: ProfileInfo) {
        profileLock.lock()
        current = next
        started = next.folder
        profileLock.unlock()
        KeycoveCore.start(dataDir: next.folder, language: languageCode)
    }
}
