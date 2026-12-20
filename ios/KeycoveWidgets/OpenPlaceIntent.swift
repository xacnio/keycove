import AppIntents
import Foundation

/// Opens Keycove at one of its places (`generator`, `new`, `search`), for the Control Center buttons (iOS 18+). Part of
/// both the app and the widget extension, so the system can open the app for it. Wherever it runs, it leaves the place in
/// the App Group for the app to take when it comes up (`QuickActions.takeHandoff`); nothing of the vault is read here.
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
