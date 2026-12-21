// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import UserNotifications
import KeycoveCore

/// Renewal reminders as local notifications: one per due day at the chosen hour, giving only a count.
/// Scheduled for the active profile on unlock or item change. Permission is asked only from the setting
/// or a first reminder, never at launch.
@MainActor
final class RenewalNotifications: ObservableObject {
    static let shared = RenewalNotifications()

    nonisolated static let place = "renewals"
    /// renewal-0 … renewal-29 (the core sends at most 30), so a new schedule replaces the old one whole.
    nonisolated static let idPrefix = "renewal-"
    nonisolated static let ids: [String] = (0..<30).map { "renewal-\($0)" }

    nonisolated private static let enabledKey = "renewal_notifications"
    nonisolated private static let hourKey = "renewal_hour"

    static let hourChoices = Session.settingChoices.renewalHourChoices.map { Int($0) }

    @Published private(set) var status: UNAuthorizationStatus?

    private var defaults: UserDefaults { Shared.defaults }
    /// Debounce so a burst of changes (sync, bulk move) schedules once.
    private var waiting: Task<Void, Never>?
    /// Each run waits for the previous one so an older schedule never lands last.
    private var running: Task<Void, Never>?

    private init() {}

    // MARK: The setting (per profile)

    var enabled: Bool {
        defaults.object(forKey: Shared.scoped(Self.enabledKey)) as? Bool ?? Session.settingChoices.renewalNotifications
    }

    var hour: Int {
        defaults.object(forKey: Shared.scoped(Self.hourKey)) as? Int ?? Int(Session.settingChoices.renewalHour)
    }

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

    /// Asks for permission if never asked; schedules again once answered.
    func reminderSet() {
        guard enabled else { return }
        Task {
            if await askIfNeeded() { scheduleSoon() }
        }
    }

    static func forget(profile id: String) {
        Shared.defaults.removeObject(forKey: Shared.scoped(enabledKey, profile: id))
        Shared.defaults.removeObject(forKey: Shared.scoped(hourKey, profile: id))
    }

    // MARK: Permission

    var denied: Bool { status == .denied }

    var undecided: Bool { status == .notDetermined }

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

    @discardableResult
    func askIfNeeded() async -> Bool {
        var now = await readStatus()
        if now == .notDetermined {
            _ = try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound])
            now = await readStatus()
        }
        return Self.allows(now)
    }

    /// Rechecks permission (e.g. back from Settings) and schedules if just granted.
    func recheck() async {
        let was = allowed
        await readStatus()
        if !was && allowed && enabled { schedule() }
    }

    // MARK: Scheduling

    func scheduleSoon() {
        waiting?.cancel()
        waiting = Task {
            try? await Task.sleep(nanoseconds: 1_000_000_000)
            guard !Task.isCancelled else { return }
            schedule()
        }
    }

    func schedule() {
        let previous = running
        running = Task {
            await previous?.value
            await replace()
        }
    }

    func clear() {
        waiting?.cancel()
        let previous = running
        running = Task {
            await previous?.value
            Self.remove(from: UNUserNotificationCenter.current(), delivered: true)
        }
    }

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
        // Never prompts here: only the setting or an item's reminder does.
        let now = await readStatus()
        guard Self.allows(now) else { return }

        let profile = Shared.profileId
        let hour = self.hour
        let date = Date()
        let nowMs = Int64((date.timeIntervalSince1970 * 1000).rounded())
        let offset = Int32(TimeZone.current.secondsFromGMT(for: date) / 60)
        let plan: RenewalSchedule
        do {
            // Reads item secrets (password change dates): off the main thread.
            plan = try await session.work {
                try KeycoveCore.renewalAlerts(nowMs: nowMs, tzOffsetMinutes: offset, hour: UInt32(clamping: hour))
            }
        } catch {
            return
        }
        // State changed meanwhile: whatever changed it reschedules or clears.
        guard enabled, self.hour == hour, session.state == .unlocked, Shared.profileId == profile else { return }

        let pending = await center.pendingNotificationRequests()
        let stray = pending.map(\.identifier).filter { $0.hasPrefix(Self.idPrefix) }
        center.removePendingNotificationRequests(withIdentifiers: Self.ids + stray)

        let calendar = Calendar.current
        for (index, alert) in plan.alerts.prefix(Self.ids.count).enumerated() {
            let content = UNMutableNotificationContent()
            // The core's texts: a count, never item names.
            content.title = alert.title
            content.body = alert.body
            content.sound = .default
            content.threadIdentifier = "renewal"
            content.userInfo = ["place": Self.place]
            // Local day of the core's moment at the chosen hour, so a clock change keeps the hour.
            let moment = Date(timeIntervalSince1970: Double(alert.atMs) / 1000)
            var parts = calendar.dateComponents([.year, .month, .day], from: moment)
            parts.hour = hour
            parts.minute = 0
            let trigger = UNCalendarNotificationTrigger(dateMatching: parts, repeats: false)
            let request = UNNotificationRequest(identifier: Self.ids[index], content: content, trigger: trigger)
            try? await center.add(request)
        }
    }

    nonisolated private static func remove(from center: UNUserNotificationCenter, delivered: Bool = false) {
        center.removePendingNotificationRequests(withIdentifiers: ids)
        if delivered { center.removeDeliveredNotifications(withIdentifiers: ids) }
    }

    // MARK: Showing

    static func hourLabel(_ hour: Int) -> String {
        guard let date = Calendar.current.date(bySettingHour: hour, minute: 0, second: 0, of: Date()) else {
            return "\(hour):00"
        }
        return DateFormatter.localizedString(from: date, dateStyle: .none, timeStyle: .short)
    }
}

/// Set at launch (`AppDelegate`) so a tap that starts the app arrives here.
extension AppDelegate: UNUserNotificationCenterDelegate {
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

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        completionHandler([.banner, .list, .sound])
    }
}
