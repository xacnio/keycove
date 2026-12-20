import SwiftUI
import UserNotifications
import KeycoveCore

/// Renewal reminders as notifications (`renewalAlerts`): on each day a reminder falls due or comes within a week, one
/// notification at the hour chosen that says only how many items, never which. The system keeps them, so they come with
/// the vault locked and the app closed; they are worked out again whenever the vault opens or its items change.
///
/// The setting and its hour belong to the profile in use (`Shared.scoped`); the schedule is the active profile's only, so
/// switching profiles takes the last one's away and the next unlock schedules the new one's. The system is asked for
/// permission when the setting is turned on or the first reminder is set on an item, never at launch. A tap opens the
/// renewal list (`QuickActions`, place `renewals`). (Android's `RenewalAlarms`.)
@MainActor
final class RenewalNotifications: ObservableObject {
    static let shared = RenewalNotifications()

    /// Where a notification's tap goes (`QuickActions`).
    nonisolated static let place = "renewals"
    /// Every request is one of `renewal-0` … `renewal-29` (the core sends 30 at most), so a new schedule replaces the last
    /// one whole.
    nonisolated static let idPrefix = "renewal-"
    nonisolated static let ids: [String] = (0..<30).map { "renewal-\($0)" }

    nonisolated private static let enabledKey = "renewal_notifications"
    nonisolated private static let hourKey = "renewal_hour"

    /// The hours offered, the same on every app.
    static let hourChoices = Session.settingChoices.renewalHourChoices.map { Int($0) }

    /// What the system allows; nil until read.
    @Published private(set) var status: UNAuthorizationStatus?

    private var defaults: UserDefaults { Shared.defaults }
    /// The short wait before scheduling, so a burst of changes (a sync, a bulk move) schedules once.
    private var waiting: Task<Void, Never>?
    /// The last schedule or clear: each waits for the one before, so an older one never lands after a newer one.
    private var running: Task<Void, Never>?

    private init() {}

    // MARK: The setting (per profile)

    /// On unless turned off (the core's default).
    var enabled: Bool {
        defaults.object(forKey: Shared.scoped(Self.enabledKey)) as? Bool ?? Session.settingChoices.renewalNotifications
    }

    /// The local hour the notifications come at.
    var hour: Int {
        defaults.object(forKey: Shared.scoped(Self.hourKey)) as? Int ?? Int(Session.settingChoices.renewalHour)
    }

    /// On asks the system first (its prompt shows only the first time); off takes every scheduled one away.
    func setEnabled(_ on: Bool) {
        defaults.set(on, forKey: Shared.scoped(Self.enabledKey))
        objectWillChange.send()
        if on {
            Task {
                await askIfNeeded()
                schedule()
            }
        } else {
            clear()
        }
    }

    func setHour(_ value: Int) {
        defaults.set(value, forKey: Shared.scoped(Self.hourKey))
        objectWillChange.send()
        schedule()
    }

    /// A reminder was set on an item: with the setting on, the system is asked now if it never was. The save that follows
    /// schedules; this schedules again once the answer is in.
    func reminderSet() {
        guard enabled else { return }
        Task {
            if await askIfNeeded() { scheduleSoon() }
        }
    }

    /// What was kept for a removed profile.
    static func forget(profile id: String) {
        Shared.defaults.removeObject(forKey: Shared.scoped(enabledKey, profile: id))
        Shared.defaults.removeObject(forKey: Shared.scoped(hourKey, profile: id))
    }

    // MARK: Permission

    /// The system said no: the settings page offers its Settings.
    var denied: Bool { status == .denied }

    /// Never asked yet: the settings page offers to ask.
    var undecided: Bool { status == .notDetermined }

    /// The settings page's Allow notifications.
    func allow() {
        Task {
            if await askIfNeeded() { schedule() }
        }
    }

    var allowed: Bool {
        guard let status else { return false }
        return Self.allows(status)
    }

    nonisolated private static func allows(_ status: UNAuthorizationStatus) -> Bool {
        switch status {
        case .authorized, .provisional, .ephemeral: return true
        default: return false
        }
    }

    @discardableResult
    func readStatus() async -> UNAuthorizationStatus {
        let settings = await UNUserNotificationCenter.current().notificationSettings()
        let now = settings.authorizationStatus
        status = now
        return now
    }

    /// Asks the system when it has not been asked yet. True when notifications may show.
    @discardableResult
    func askIfNeeded() async -> Bool {
        var now = await readStatus()
        if now == .notDetermined {
            _ = try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound])
            now = await readStatus()
        }
        return Self.allows(now)
    }

    /// Reads the permission again (the settings page appearing, the app coming back from Settings): one just given
    /// there schedules at once.
    func recheck() async {
        let was = allowed
        await readStatus()
        if !was && allowed && enabled { schedule() }
    }

    // MARK: Scheduling

    /// After the vault opened or its items changed: a moment later.
    func scheduleSoon() {
        waiting?.cancel()
        waiting = Task {
            try? await Task.sleep(nanoseconds: 1_000_000_000)
            guard !Task.isCancelled else { return }
            schedule()
        }
    }

    /// Works the schedule out again and gives it to the system in place of the last one.
    func schedule() {
        let previous = running
        running = Task {
            await previous?.value
            await replace()
        }
    }

    /// Off, the profile in use changed or its vault went: nothing of it stays scheduled or shown.
    func clear() {
        waiting?.cancel()
        let previous = running
        running = Task {
            await previous?.value
            Self.remove(from: UNUserNotificationCenter.current(), delivered: true)
        }
    }

    /// The profile in use changed: the last one's notifications go, and the settings page reads the next one's setting.
    func profileChanged() {
        clear()
        objectWillChange.send()
    }

    private func replace() async {
        let center = UNUserNotificationCenter.current()
        guard enabled else {
            Self.remove(from: center)
            return
        }
        let session = Session.shared
        guard session.state == .unlocked else { return }
        // Never asked here: the prompt comes only from the setting or an item's reminder.
        let now = await readStatus()
        guard Self.allows(now) else { return }

        let profile = Shared.profileId
        let hour = self.hour
        let date = Date()
        let nowMs = Int64((date.timeIntervalSince1970 * 1000).rounded())
        let offset = Int32(TimeZone.current.secondsFromGMT(for: date) / 60)
        let plan: RenewalSchedule
        do {
            // It opens the items' secrets (when each password last changed): off the main thread.
            plan = try await session.work {
                try KeycoveCore.renewalAlerts(nowMs: nowMs, tzOffsetMinutes: offset, hour: UInt32(clamping: hour))
            }
        } catch {
            return
        }
        // Locked, another profile, or the setting changed meanwhile: what changed it schedules (or clears) on its own.
        guard enabled, self.hour == hour, session.state == .unlocked, Shared.profileId == profile else { return }

        let pending = await center.pendingNotificationRequests()
        let stray = pending.map(\.identifier).filter { $0.hasPrefix(Self.idPrefix) }
        center.removePendingNotificationRequests(withIdentifiers: Self.ids + stray)

        let calendar = Calendar.current
        // At most one per identifier.
        for (index, alert) in plan.alerts.prefix(Self.ids.count).enumerated() {
            let content = UNMutableNotificationContent()
            // The core's texts: how many, never which.
            content.title = alert.title
            content.body = alert.body
            content.sound = .default
            content.threadIdentifier = "renewal"
            content.userInfo = ["place": Self.place]
            // The local day of the core's moment, at the hour set: a clock change since then leaves the hour as chosen.
            let moment = Date(timeIntervalSince1970: Double(alert.atMs) / 1000)
            var parts = calendar.dateComponents([.year, .month, .day], from: moment)
            parts.hour = hour
            parts.minute = 0
            let trigger = UNCalendarNotificationTrigger(dateMatching: parts, repeats: false)
            let request = UNNotificationRequest(identifier: Self.ids[index], content: content, trigger: trigger)
            try? await center.add(request)
        }
    }

    /// Takes the scheduled renewal notifications away; `delivered` also those already in Notification Center.
    nonisolated private static func remove(from center: UNUserNotificationCenter, delivered: Bool = false) {
        center.removePendingNotificationRequests(withIdentifiers: ids)
        if delivered { center.removeDeliveredNotifications(withIdentifiers: ids) }
    }

    // MARK: Showing

    /// "10:00" or "10 AM", as the phone shows times.
    static func hourLabel(_ hour: Int) -> String {
        guard let date = Calendar.current.date(bySettingHour: hour, minute: 0, second: 0, of: Date()) else {
            return "\(hour):00"
        }
        return DateFormatter.localizedString(from: date, dateStyle: .none, timeStyle: .short)
    }
}

/// The notifications' taps and those that come while the app is open. Set at launch (`AppDelegate`), so a tap that starts
/// the app reaches it too.
extension AppDelegate: UNUserNotificationCenterDelegate {
    /// A tap: the place it names (the renewal list), once the vault is open.
    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        if let place = response.notification.request.content.userInfo["place"] as? String {
            Task { @MainActor in QuickActions.shared.handle(place) }
        }
        completionHandler()
    }

    /// One that comes while the app is open shows as a banner all the same.
    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        completionHandler([.banner, .list, .sound])
    }
}
