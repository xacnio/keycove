import SwiftUI
import UIKit
import UserNotifications
import KeycoveCore

/// Ways into the app other than its icon: the icon's long-press menu, `keycove://` links from the widgets and the Control
/// Center buttons, the Shortcuts actions and the renewal notifications. Each names a place: `new` (a new login),
/// `generator`, `search`, `lock` or `renewals` (the security check's renewal list). The icon's menu also lists the
/// profiles, with more than one (`openProfile`); no link or intent can switch profiles.
/// Lock locks at once; the others wait in `pending` until the vault is open, then the app goes there. (Android's
/// `Shortcuts`.)
@MainActor
final class QuickActions: ObservableObject {
    static let shared = QuickActions()

    /// A place to open once the vault is unlocked.
    @Published var pending: String?

    /// Where a widget or Control Center button running outside the app leaves its place for the app (App Group).
    nonisolated static let handoffKey = "quick_action_pending"

    static let places: Set<String> = ["new", "generator", "search", "lock", RenewalNotifications.place]

    func handle(_ place: String) {
        guard Self.places.contains(place) else { return }
        if place == "lock" {
            if Session.shared.state == .unlocked { Session.shared.lockNow() }
            return
        }
        pending = place
    }

    /// An item chosen in Spotlight.
    func open(item id: String) {
        pending = "item:" + id
    }

    /// `keycove://generator` and the like.
    func handle(url: URL) {
        guard url.scheme == "keycove" else { return }
        handle(url.host ?? url.path.trimmingCharacters(in: CharacterSet(charactersIn: "/")))
    }

    /// A place left by a widget's intent that ran outside the app.
    func takeHandoff() {
        guard let place = Shared.defaults.string(forKey: Self.handoffKey) else { return }
        Shared.defaults.removeObject(forKey: Self.handoffKey)
        handle(place)
    }

    /// Goes to the waiting place, now that the vault is open.
    func perform(with router: Router) {
        guard let place = pending else { return }
        pending = nil
        switch place {
        case "new": router.open(.new("login"))
        case "generator": router.openTab(.generator)
        case "search": router.searchHome()
        case RenewalNotifications.place: if router.current != .renewals { router.open(.renewals) }
        case let place where place.hasPrefix("item:"): router.open(.detail(String(place.dropFirst(5))))
        default: break
        }
    }

    // MARK: Profiles

    /// The type of a profile's item in the icon's menu; its `userInfo` names the profile (`profileIdKey`).
    nonisolated static let profileType = "profile"
    nonisolated static let profileIdKey = "id"

    /// A profile chosen in the icon's menu. The one in use just opens (its lock screen, or the vault while it is open);
    /// another is switched to as the profile menu does: the open vault locks and the next one's lock screen shows. One
    /// removed since the menu was made, or a first-run setup underway (which offers no profile menu either), just opens.
    func openProfile(_ id: String) {
        // A fresh way in: a place asked before (and never reached) is not gone to in the next profile.
        pending = nil
        let profiles = ProfileList.shared
        guard id != Shared.profileId, profiles.all.contains(where: { $0.id == id }) else { return }
        guard Session.shared.state != .none else { return }
        Task { @MainActor in await profiles.switchTo(id) }
    }

    /// An item of the icon's menu, from the app delegate (at launch) or the scene delegate (later).
    nonisolated static func take(_ item: UIApplicationShortcutItem) {
        let type = item.type
        let profile = item.userInfo?[profileIdKey] as? String
        Task { @MainActor in
            if type == QuickActions.profileType {
                if let profile { QuickActions.shared.openProfile(profile) }
            } else {
                QuickActions.shared.handle(type)
            }
        }
    }

    // MARK: The icon's menu

    /// iOS shows four items at most.
    private static let maxItems = 4
    /// Room kept for at least one of the places.
    private static let maxProfileItems = 3

    /// The icon's long-press menu, in the phone's language. With more than one profile, the profiles come first (by name,
    /// in the list's order; the one in use marked, and always among them), up to three; the places fill what is left, in
    /// the order they matter: a new login, the generator, search, lock. `profiles` is the list as it is about to be
    /// (`ProfileList.$all` tells before it changes); nil reads the list now.
    static func publishShortcutItems(profiles: [ProfileInfo]? = nil) {
        let profiles = profiles ?? ProfileList.shared.all
        var people: [ProfileInfo] = []
        if profiles.count > 1 {
            var chosen = Set(profiles.filter(\.active).prefix(1).map(\.id))
            for profile in profiles where chosen.count < maxProfileItems { chosen.insert(profile.id) }
            people = profiles.filter { chosen.contains($0.id) }
        }
        let profileItems = people.map { profile -> UIApplicationShortcutItem in
            let info: [String: NSSecureCoding] = [profileIdKey: profile.id as NSString]
            // The icon can't take the profile's colour: a person, ticked for the one in use as in the profile menu.
            return UIApplicationShortcutItem(
                type: profileType,
                localizedTitle: profile.name,
                localizedSubtitle: profile.active ? L("profile_active") : nil,
                icon: UIApplicationShortcutIcon(
                    systemImageName: profile.active ? "person.crop.circle.fill.badge.checkmark" : "person.crop.circle.fill"
                ),
                userInfo: info
            )
        }
        let places = [
            UIApplicationShortcutItem(
                type: "new", localizedTitle: L("shortcut_new_login"), localizedSubtitle: nil,
                icon: UIApplicationShortcutIcon(systemImageName: "plus"), userInfo: nil
            ),
            UIApplicationShortcutItem(
                type: "generator", localizedTitle: L("shortcut_generator"), localizedSubtitle: nil,
                icon: UIApplicationShortcutIcon(systemImageName: "dice"), userInfo: nil
            ),
            UIApplicationShortcutItem(
                type: "search", localizedTitle: L("shortcut_search"), localizedSubtitle: nil,
                icon: UIApplicationShortcutIcon(systemImageName: "magnifyingglass"), userInfo: nil
            ),
            UIApplicationShortcutItem(
                type: "lock", localizedTitle: L("shortcut_lock"), localizedSubtitle: nil,
                icon: UIApplicationShortcutIcon(systemImageName: "lock"), userInfo: nil
            ),
        ]
        UIApplication.shared.shortcutItems = profileItems + places.prefix(maxItems - profileItems.count)
    }
}

/// Receives the icon's long-press menu: at launch through the scene's options, later through the scene delegate. And the
/// renewal notifications' taps (`RenewalNotifications.swift`), from launch on.
final class AppDelegate: NSObject, UIApplicationDelegate {
    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
        // Before launch ends, so the tap that started the app is delivered here too. Asks nothing of the person.
        UNUserNotificationCenter.current().delegate = self
        return true
    }

    func application(
        _ application: UIApplication,
        configurationForConnecting connectingSceneSession: UISceneSession,
        options: UIScene.ConnectionOptions
    ) -> UISceneConfiguration {
        if let item = options.shortcutItem { QuickActions.take(item) }
        // A Credential Exchange that started the app (SwiftUI's `onContinueUserActivity` may also see it; taken once).
        for activity in options.userActivities { CredentialExchange.take(activity) }
        let configuration = UISceneConfiguration(name: nil, sessionRole: connectingSceneSession.role)
        configuration.delegateClass = SceneDelegate.self
        return configuration
    }
}

final class SceneDelegate: NSObject, UIWindowSceneDelegate {
    func windowScene(
        _ windowScene: UIWindowScene,
        performActionFor shortcutItem: UIApplicationShortcutItem,
        completionHandler: @escaping (Bool) -> Void
    ) {
        QuickActions.take(shortcutItem)
        completionHandler(true)
    }
}

/// Whether the screen is being recorded, mirrored or shared: the vault is covered meanwhile, unless the person turned
/// screen recording protection off (`allowance`). (iOS can't keep the vault out of a screenshot, but it can keep it out
/// of a recording.) The app switcher's cover is not this: it always stays.
///
/// Turning it off is an allowance the core seals for this vault on this iPhone (`sealCaptureAllowance`), kept in the
/// shared settings for the profile; it opens only while the vault is unlocked, and anything missing, changed or run out
/// opens nothing: protection on. "Until the vault locks" is never stored, only kept here until the lock.
@MainActor
final class ScreenCapture: ObservableObject {
    static let shared = ScreenCapture()

    /// How the protection stands now.
    enum Allowance: Equatable {
        case on
        case timed(until: Date)
        case untilLock
        case permanent
    }

    /// The setting's choices, in the order offered.
    enum Choice: String, CaseIterable, Identifiable {
        case on, off15m, off1h, offUntilLock, offAlways

        var id: String { rawValue }

        var label: String {
            switch self {
            case .on: return L("capture_on")
            case .off15m: return L("capture_off_15m")
            case .off1h: return L("capture_off_1h")
            case .offUntilLock: return L("capture_off_lock")
            case .offAlways: return L("capture_off_always")
            }
        }
    }

    @Published private(set) var captured = UIScreen.main.isCaptured
    /// Always `on` while the vault is locked.
    @Published private(set) var allowance: Allowance = .on

    /// Whether the recording cover shows now.
    var covers: Bool { captured && allowance == .on }

    /// "Off until the vault locks", for this unlock only.
    private var untilLock = false
    /// Reads the allowance again when a timed one runs out.
    private var expiry: Task<Void, Never>?

    /// Where this profile's sealed allowance is kept.
    private var storeKey: String { Shared.scoped("capture_allowance") }

    private init() {
        NotificationCenter.default.addObserver(forName: UIScreen.capturedDidChangeNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated {
                ScreenCapture.shared.captured = UIScreen.main.isCaptured
            }
        }
    }

    /// Reads the stored allowance again: on every unlock, lock and return to the app (`Session.refresh`), and when a
    /// timed one runs out. Locked, missing, forged, voided or run out: protection on (and a record that doesn't open is
    /// deleted).
    func reapply() {
        expiry?.cancel()
        expiry = nil
        guard KeycoveCore.isUnlocked() else {
            untilLock = false
            set(.on)
            return
        }
        if let sealed = Shared.defaults.data(forKey: storeKey) {
            if let opened = KeycoveCore.openCaptureAllowance(sealed: sealed) {
                if opened.mode == "permanent" {
                    set(.permanent)
                    return
                }
                if opened.mode == "timed", let ms = opened.untilMs {
                    let until = Date(timeIntervalSince1970: Double(ms) / 1000)
                    if until > Date() {
                        set(.timed(until: until))
                        schedule(until)
                        return
                    }
                }
            }
            Shared.defaults.removeObject(forKey: storeKey)
        }
        set(untilLock ? .untilLock : .on)
    }

    /// Applies a choice. The Off ones must come after the person confirmed it is them (Face ID or the master password):
    /// the core only checks that the vault is open.
    func choose(_ choice: Choice) async throws {
        let key = storeKey
        switch choice {
        case .on:
            // The stored record goes first: protection is back on even if voiding the old ones fails.
            untilLock = false
            Shared.defaults.removeObject(forKey: key)
            try? await Session.shared.work { try KeycoveCore.revokeCaptureAllowances() }
        case .offUntilLock:
            try await Session.shared.work { try KeycoveCore.revokeCaptureAllowances() }
            Shared.defaults.removeObject(forKey: key)
            untilLock = true
        case .off15m, .off1h, .offAlways:
            let mode = choice == .offAlways ? "permanent" : "timed"
            let minutes: Double = choice == .off15m ? 15 : 60
            let untilMs: Int64? = choice == .offAlways
                ? nil
                : Int64((Date().timeIntervalSince1970 + minutes * 60) * 1000)
            let sealed = try await Session.shared.work { try KeycoveCore.sealCaptureAllowance(mode: mode, untilMs: untilMs) }
            untilLock = false
            Shared.defaults.set(sealed, forKey: key)
        }
        reapply()
    }

    private func set(_ next: Allowance) {
        if next != allowance { allowance = next }
    }

    private func schedule(_ until: Date) {
        let wait = max(0, until.timeIntervalSinceNow) + 0.5
        expiry = Task { [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(wait * 1_000_000_000))
            guard !Task.isCancelled else { return }
            self?.reapply()
        }
    }
}

/// The setting's state in a few words: "On", "Off · 12 min left", "Off until lock", "Off".
func captureStatus(_ allowance: ScreenCapture.Allowance, now: Date = Date()) -> String {
    switch allowance {
    case .on: return L("capture_on")
    case .timed(let until): return L("capture_off_left", max(1, Int((until.timeIntervalSince(now) / 60).rounded(.up))))
    case .untilLock: return L("capture_off_until_lock")
    case .permanent: return L("capture_off_always")
    }
}
