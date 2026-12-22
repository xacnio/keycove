// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import UIKit
import UserNotifications
import KeycoveCore

/// Lock runs at once; other places wait in `pending` until the vault is open.
@MainActor
final class QuickActions: ObservableObject {
    static let shared = QuickActions()

    @Published var pending: String?

    /// App Group key where out-of-process widgets and controls leave their place.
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

    func open(item id: String) {
        pending = "item:" + id
    }

    /// Any app or page can open these: only the places the widgets use, never the lock.
    func handle(url: URL) {
        guard url.scheme == "keycove" else { return }
        let place = url.host ?? url.path.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        guard ["new", "generator", "search"].contains(place) else { return }
        handle(place)
    }

    func takeHandoff() {
        guard let place = Shared.defaults.string(forKey: Self.handoffKey) else { return }
        Shared.defaults.removeObject(forKey: Self.handoffKey)
        handle(place)
    }

    func perform(with router: Router) {
        // The editor asks first; discarding or saving brings us back here.
        guard let place = pending, !router.unsaved else { return }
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

    nonisolated static let profileType = "profile"
    nonisolated static let profileIdKey = "id"

    /// The active profile just opens; another is switched to as in the profile menu.
    func openProfile(_ id: String) {
        // Drop a place asked for in the previous profile.
        pending = nil
        let profiles = ProfileList.shared
        guard id != Shared.profileId, profiles.all.contains(where: { $0.id == id }) else { return }
        guard Session.shared.state != .none else { return }
        Task { @MainActor in await profiles.switchTo(id) }
    }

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
    /// Leaves room for at least one place.
    private static let maxProfileItems = 3

    /// `profiles`: the list about to be set (`ProfileList.$all` fires before it changes); nil reads it now.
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
            // Shortcut icons can't take the profile colour.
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

final class AppDelegate: NSObject, UIApplicationDelegate {
    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
        // Set before launch finishes so the launching tap is delivered here too.
        UNUserNotificationCenter.current().delegate = self
        PrivacyShield.shared.start()
        CrashReports.shared.start()
        return true
    }

    func application(
        _ application: UIApplication,
        configurationForConnecting connectingSceneSession: UISceneSession,
        options: UIScene.ConnectionOptions
    ) -> UISceneConfiguration {
        if let item = options.shortcutItem { QuickActions.take(item) }
        // SwiftUI's onContinueUserActivity may also see it; `take` dedupes.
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

/// Covers the vault while the screen is recorded, mirrored or shared, unless capture is allowed.
/// The allowance is sealed by the core per vault and device and only opens while unlocked;
/// anything missing, changed or expired means protection on. "Until lock" is never stored.
@MainActor
final class ScreenCapture: ObservableObject {
    static let shared = ScreenCapture()

    enum Allowance: Equatable {
        case on
        case timed(until: Date)
        case untilLock
        case permanent
    }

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

    var covers: Bool { captured && allowance == .on }

    /// "Off until lock": in memory only, for this unlock.
    private var untilLock = false
    private var expiry: Task<Void, Never>?

    private var storeKey: String { Shared.scoped("capture_allowance") }

    private init() {
        NotificationCenter.default.addObserver(forName: UIScreen.capturedDidChangeNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated {
                ScreenCapture.shared.captured = UIScreen.main.isCaptured
            }
        }
    }

    /// Locked, missing, forged, voided or expired means protection on; unreadable records are deleted.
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

    /// Off choices need the user verified first (Face ID or master password):
    /// the core only checks that the vault is open.
    func choose(_ choice: Choice) async throws {
        let key = storeKey
        switch choice {
        case .on:
            // Stored record first: protection is back on even if voiding the old ones fails.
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

func captureStatus(_ allowance: ScreenCapture.Allowance, now: Date = Date()) -> String {
    switch allowance {
    case .on: return L("capture_on")
    case .timed(let until): return L("capture_off_left", max(1, Int((until.timeIntervalSince(now) / 60).rounded(.up))))
    case .untilLock: return L("capture_off_until_lock")
    case .permanent: return L("capture_off_always")
    }
}
