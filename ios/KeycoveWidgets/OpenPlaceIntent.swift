// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import AppIntents
import Foundation

/// Control Center buttons (iOS 18+). In both app and widget targets so the system can open the app.
/// Leaves the place in the App Group for QuickActions.takeHandoff; reads nothing from the vault.
@available(iOS 18.0, *)
struct OpenPlaceIntent: AppIntent {
    static var title: LocalizedStringResource = "widget_name"
    static var openAppWhenRun = true
    static var isDiscoverable = false

    @Parameter(title: "widget_name")
    var place: String

    init() {}

    init(place: String) {
        self.place = place
    }

    func perform() async throws -> some IntentResult {
        UserDefaults(suiteName: "group.dev.xacnio.keycove")?.set(place, forKey: "quick_action_pending")
        return .result()
    }
}
