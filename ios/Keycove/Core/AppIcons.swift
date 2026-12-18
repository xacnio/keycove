import SwiftUI
import UIKit

/// The app icons the person can choose between: the drawings in `design/app-icons`. The default is the
/// primary icon (`AppIcon`); each other one is an alternate icon `AppIcon-<id>`
/// (`ASSETCATALOG_COMPILER_ALTERNATE_APPICON_NAMES` in project.yml). Written by `scripts/icongen`.
enum AppIcons {
    struct Icon: Identifiable, Hashable {
        let id: String

        /// The asset of its small picture, for the picker.
        var preview: String { "Preview-\(id)" }
        /// The text key of its name (`app_icon_<id>`).
        var label: String { L("app_icon_\(id)") }
        /// What `setAlternateIconName` takes: nil for the primary icon.
        var alternateName: String? { id == AppIcons.defaultId ? nil : "AppIcon-\(id)" }
    }

    static let defaultId = "violet"

    /// In the order of the desktop's picker: Violet Current in its accents, then the others.
    static let all: [Icon] = [
        "violet", "blue", "cyan", "green", "amber", "orange", "pink", "red",
        "aurora", "night", "fold", "channel", "cove", "harbour", "mono",
    ].map(Icon.init)

    @MainActor
    static var supportsChange: Bool { UIApplication.shared.supportsAlternateIcons }

    /// Where the icon in use is noted for the AutoFill extension, which shows it but can't ask the system.
    static let sharedKey = "app_icon_id"

    /// The icon in use now.
    @MainActor
    static func current() -> Icon {
        let name = UIApplication.shared.alternateIconName
        let icon = all.first { $0.alternateName == name } ?? all[0]
        if Shared.defaults.string(forKey: sharedKey) != icon.id { Shared.defaults.set(icon.id, forKey: sharedKey) }
        return icon
    }

    /// Switches the home screen icon (iOS shows its own "You have changed the icon" alert).
    @MainActor
    static func set(_ icon: Icon) async throws {
        try await UIApplication.shared.setAlternateIconName(icon.alternateName)
        Shared.defaults.set(icon.id, forKey: sharedKey)
    }
}
