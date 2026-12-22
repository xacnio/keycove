// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import KeycoveCore

enum VaultState { case none, locked, unlocked }

/// Publishes the core's vault state and items, and auto-locks on idle and on leaving the app.
@MainActor
final class Session: ObservableObject {
    static let shared = Session()

    @Published private(set) var state: VaultState = .none
    @Published private(set) var all: [Item] = []
    /// Excluded from every list, count, search and suggestion fed by `all`.
    @Published private(set) var archived: [Item] = []
    @Published var olderVault: RollbackNotice?
    /// The faces or fingers on the iPhone aren't the ones the vault was sealed for.
    @Published var askingBiometric = false
    /// The newest change in the copy just brought from the cloud, to tell.
    @Published var restoredNewest: Date?
    /// Locked before the new Secret Key was confirmed: the lock screen says where it is.
    @Published private(set) var keyUnseen = false

    /// Keeps `refresh()` from changing state while a screen must stay up (the new Secret Key).
    var holdRefresh = false

    private var lockTask: Task<Void, Never>?
    private var defaults: UserDefaults { Shared.defaults }

    nonisolated static let settingChoices = KeycoveCore.settingsDefaults()

    /// Each profile's own, or a profile added from the lock screen could loosen another's.
    private static let ruleNames = [
        "lock_minutes", "lock_on_leave_seconds", "lock_with_screen", "section_lock_minutes", "watch_codes", "spotlight_enabled",
    ]
    /// Set once the rules, app-wide before, were copied to each profile.
    private static let rulesScopedKey = "lock_rules_scoped"

    private static func giveEachProfileItsRules(_ profiles: [String]) {
        let defaults = Shared.defaults
        guard !defaults.bool(forKey: rulesScopedKey) else { return }
        for id in profiles where id != Shared.firstProfile {
            for name in ruleNames {
                if let value = defaults.object(forKey: name) { defaults.set(value, forKey: Shared.scoped(name, profile: id)) }
            }
        }
        defaults.set(true, forKey: rulesScopedKey)
    }

    /// For a profile being removed (never the active one).
    static func forgetRules(profile id: String) {
        for name in ruleNames { Shared.defaults.removeObject(forKey: Shared.scoped(name, profile: id)) }
    }

    /// 0 = lock only on leave or by hand.
    var lockMinutes: Int {
        get { defaults.object(forKey: Shared.scoped("lock_minutes")) as? Int ?? Int(Self.settingChoices.autoLockMinutes) }
        set {
            defaults.set(newValue, forKey: Shared.scoped("lock_minutes"))
            objectWillChange.send()
            touch()
        }
    }

    /// 0 locks at once; `neverOnLeave` defers to the other rules.
    /// The core maps the legacy `lock_with_screen` switch (off = never).
    var lockOnLeaveSeconds: Int {
        get {
            let stored = (defaults.object(forKey: Shared.scoped("lock_on_leave_seconds")) as? Int).map { Int32(clamping: $0) }
            let oldSwitch = defaults.object(forKey: Shared.scoped("lock_with_screen")) as? Bool
            return Int(KeycoveCore.lockOnLeaveSecondsOf(stored: stored, oldLockWithScreen: oldSwitch))
        }
        set {
            defaults.set(newValue, forKey: Shared.scoped("lock_on_leave_seconds"))
            objectWillChange.send()
        }
    }

    static let neverOnLeave = -1

    /// 10–90, as on the desktop. Any thread.
    nonisolated static var clipboardSeconds: Int {
        get { Shared.defaults.object(forKey: "clipboard_seconds") as? Int ?? Int(settingChoices.clipboardSeconds) }
        set { Shared.defaults.set(newValue, forKey: "clipboard_seconds") }
    }

    /// 10–60.
    nonisolated static var revealSeconds: Int {
        get { Shared.defaults.object(forKey: "reveal_seconds") as? Int ?? Int(settingChoices.revealSeconds) }
        set { Shared.defaults.set(newValue, forKey: "reveal_seconds") }
    }

    /// Off by default. Icons come from the login's own site, never an icon service.
    var fetchSiteIcons: Bool {
        get { defaults.bool(forKey: "fetch_site_icons") }
        set {
            defaults.set(newValue, forKey: "fetch_site_icons")
            objectWillChange.send()
            if newValue { siteIconsSoon() } else { KeycoveCore.stopSiteIcons() }
        }
    }

    static let lockOptions = settingChoices.autoLockChoices.map { Int($0) }
    static let clipboardOptions = settingChoices.clipboardChoices.map { Int($0) }
    static let revealOptions = settingChoices.revealChoices.map { Int($0) }
    static let leaveOptions = settingChoices.lockOnLeaveChoices.map { Int($0) }

    /// Both in `Elapsed.seconds`: setting the date back must not keep the vault open.
    private var leftAt: TimeInterval?
    private var usedAt: TimeInterval?
    /// Counts every leave or iPhone lock that must close the vault, also while an unlock still runs
    /// (`opened(since:)`).
    private(set) var closings = 0

    /// Also while `holdRefresh` keeps `state` from following the open vault.
    private var isOpen: Bool { state == .unlocked || (holdRefresh && KeycoveCore.isUnlocked()) }

    private init() {
        // iPhone lock (with a passcode) locks the vault at once, whatever the delay.
        NotificationCenter.default.addObserver(
            forName: UIApplication.protectedDataWillBecomeUnavailableNotification, object: nil, queue: .main
        ) { _ in
            MainActor.assumeIsolated {
                let session = Session.shared
                guard KeycoveCore.shouldLock(policy: session.policy, event: .screenOff) else { return }
                session.closings += 1
                if session.isOpen { session.lockNow() }
            }
        }
    }

    /// Shared lock rules for the core; `withScreen` is always on.
    private var policy: LockPolicy {
        LockPolicy(
            idleMinutes: UInt32(clamping: lockMinutes),
            leaveSeconds: Int32(clamping: lockOnLeaveSeconds),
            withScreen: true
        )
    }

    func didLeave() {
        leftAt = Elapsed.seconds
        guard KeycoveCore.shouldLock(policy: policy, event: .left(seconds: 0)) else { return }
        closings += 1
        if isOpen { lockNow() }
    }

    /// After an unlock or a new vault, with `closings` as it was before the work began: locks again when
    /// the app was left or the iPhone locked meanwhile. False: locked.
    @discardableResult
    func opened(since mark: Int) -> Bool {
        guard mark == closings else {
            lockNow()
            return false
        }
        refresh()
        return true
    }

    /// The new vault is open; `state` waits until its Secret Key is confirmed. False: locked meanwhile.
    func holdForSecretKey(since mark: Int) -> Bool {
        holdRefresh = true
        guard mark == closings else {
            lockNow()
            return false
        }
        touch()
        return true
    }

    /// Before anything shows: locks if away at least the delay, or unused for the idle limit, whose timer
    /// stands still while iOS suspends the app.
    func willReturn() {
        defer { leftAt = nil }
        Keys.dropExpiredGrace()
        let away = leftAt.map { UInt64(max(0, Elapsed.seconds - $0)) }
        let leftTooLong = away.map { KeycoveCore.shouldLock(policy: policy, event: .left(seconds: $0)) } ?? false
        if leftTooLong { closings += 1 }
        guard isOpen else { return }
        if leftTooLong || idleTooLong {
            lockNow()
        } else {
            SectionLock.shared.check()
        }
    }

    private var idleTooLong: Bool {
        guard let usedAt, lockMinutes > 0 else { return false }
        return KeycoveCore.shouldLock(policy: policy, event: .idle(seconds: UInt64(max(0, Elapsed.seconds - usedAt))))
    }

    func start() {
        Shared.startVault()
        #if DEBUG
        StoreDemo.seed()
        #endif
        let profiles = KeycoveCore.profiles(root: Shared.vaultDirectory.path).map(\.id)
        Biometric.giveEachProfileItsOwn(profiles)
        Self.giveEachProfileItsRules(profiles)
        Keys.dropExpiredGrace()
        refresh()
        WatchSync.shared.update()
    }

    func refresh() {
        guard !holdRefresh else { return }
        // Back without `willReturn`: the idle limit holds before `touch` starts it anew.
        if state == .unlocked, KeycoveCore.isUnlocked(), idleTooLong {
            lockNow()
            return
        }
        let next: VaultState = KeycoveCore.isUnlocked() ? .unlocked : (KeycoveCore.hasVault() ? .locked : .none)
        if next != state { state = next }
        if next == .unlocked {
            keyUnseen = false
            if let notice = KeycoveCore.takeRollbackNotice() { olderVault = notice }
            // Records which vault this profile holds, for the others' sync.
            ProfileList.shared.noteVault()
            // One-time move of plain-text prefs into the core: never-save list (vault),
            // folded tags (sealed per profile) and generator choices.
            Shared.moveNeverSaveIntoVault()
            _ = HomeTagFold.read()
            Shared.moveGeneratorOptions()
            reload()
            GeneratorKept.shared.load()
            touch()
            CloudSync.shared.soon()
        } else {
            usedAt = nil
            askingBiometric = false
            restoredNewest = nil
            TotpCache.clear()
            HomeTagFold.clear()
            // Generator history holds passwords: drop it when locked.
            GeneratorKept.shared.empty()
            archived = []
            all = []
            // Locked: nothing to fill. Removed: no names may stay behind.
            if next == .none {
                AutofillIdentities.clear()
                WatchSync.shared.update()
                // A locked vault keeps its notifications: they fire while locked.
                RenewalNotifications.shared.clear()
            }
        }
        // Always on while locked; "until lock" ends here.
        ScreenCapture.shared.reapply()
    }

    /// After an item change; also requests a sync (`quiet` after a merge).
    func reload(quiet: Bool = false) {
        if !quiet { CloudSync.shared.soon() }
        TotpCache.clear()
        let items = (try? KeycoveCore.items()) ?? []
        // Before `all`: its observers expect the archive current.
        archived = items.filter(\.archived)
        all = items.filter { !$0.archived }
        HomeSiteIcons.prepare(all)
        // The store demo's sample items stay out of the system's AutoFill list and Spotlight.
        if !StoreDemo.active {
            AutofillIdentities.refresh()
            SpotlightIndex.refresh(items: all)
        }
        WatchSync.shared.update()
        siteIconsSoon()
        RenewalNotifications.shared.scheduleSoon()
    }

    /// Off the main thread: the core fetches one round at a time and blocks on the network.
    func siteIconsSoon() {
        guard fetchSiteIcons, state == .unlocked else { return }
        Task.detached(priority: .utility) {
            let given = (try? KeycoveCore.fetchSiteIcons()) ?? 0
            guard given > 0 else { return }
            await MainActor.run {
                let session = Session.shared
                if session.state == .unlocked { session.reload() }
            }
        }
    }

    /// Updates "last used" quietly ("last changed" stays), as filling does.
    func recordUse(_ id: String) {
        do {
            try KeycoveCore.recordUse(id: id)
        } catch {
            return
        }
        reload(quiet: true)
    }

    func touch() {
        lockTask?.cancel()
        usedAt = Elapsed.seconds
        let minutes = lockMinutes
        guard minutes > 0, KeycoveCore.isUnlocked() else { return }
        lockTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(minutes) * 60 * 1_000_000_000)
            if !Task.isCancelled { self?.lockNow() }
        }
    }

    func lockNow() {
        lockTask?.cancel()
        usedAt = nil
        // Takes the new Secret Key off the screen too.
        if holdRefresh {
            holdRefresh = false
            keyUnseen = true
        }
        Keys.clearGrace()
        CloudSync.shared.beforeLock()
        KeycoveCore.lock()
        refresh()
    }

    /// Runs slow work (key derivation, files) off the main thread.
    /// Vault types are plain values; Swift 5 mode doesn't require `Sendable`.
    nonisolated func work<T>(_ block: @escaping () throws -> T) async throws -> T {
        try await Task.detached(priority: .userInitiated) { try block() }.value
    }
}
