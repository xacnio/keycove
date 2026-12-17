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

    private static var started = false

    /// Tells the Rust vault where it lives. Once per process, in the app and in the extension.
    static func startVault() {
        guard !started else { return }
        started = true
        KeycoveCore.start(dataDir: vaultDirectory.path, language: languageCode)
    }
}
