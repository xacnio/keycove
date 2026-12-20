import SwiftUI
import KeycoveCore

enum VaultState { case none, locked, unlocked }

/// The vault as the whole app sees it. It lives in the Rust library for the process; this publishes
/// its state and the item list to the screens, and locks it after a while without use and when the
/// app is left.
@MainActor
final class Session: ObservableObject {
    static let shared = Session()

    @Published private(set) var state: VaultState = .none
    /// Every live item, sorted by title; archived items are left out (they show only in the Archive, `archived`).
    @Published private(set) var all: [Item] = []
    /// The items in the archive: kept, but out of every list, count, search and suggestion that `all` feeds.
    @Published private(set) var archived: [Item] = []
    /// Set when the vault just unlocked is an older copy than this phone last saw; the alert clears it.
    @Published var olderVault: RollbackNotice?

    /// Set while a screen must stay up although the vault is already open (the new vault's Secret Key, shown once):
    /// `refresh()` leaves the state alone until it is cleared.
    var holdRefresh = false

    private var lockTask: Task<Void, Never>?
    private var defaults: UserDefaults { Shared.defaults }

    /// The settings' defaults and the choices offered, the same on every app.
    nonisolated static let settingChoices = KeycoveCore.settingsDefaults()

    /// Minutes without use before locking; 0 locks only when the app is left or by hand.
    var lockMinutes: Int {
        get { defaults.object(forKey: "lock_minutes") as? Int ?? Int(Self.settingChoices.autoLockMinutes) }
        set {
            defaults.set(newValue, forKey: "lock_minutes")
            objectWillChange.send()
            touch()
        }
    }

    /// Seconds after leaving the app before the vault locks: 0 at once, `Session.neverOnLeave` only by the other
    /// rules (idle time, the iPhone locking, by hand). A quick trip to another app (to copy a code) asks nothing.
    /// Before this setting there was an on/off switch (`lock_with_screen`): the core reads it (off becomes "never").
    var lockOnLeaveSeconds: Int {
        get {
            let stored = (defaults.object(forKey: "lock_on_leave_seconds") as? Int).map { Int32(clamping: $0) }
            let oldSwitch = defaults.object(forKey: "lock_with_screen") as? Bool
            return Int(KeycoveCore.lockOnLeaveSecondsOf(stored: stored, oldLockWithScreen: oldSwitch))
        }
        set {
            defaults.set(newValue, forKey: "lock_on_leave_seconds")
            objectWillChange.send()
        }
    }

    static let neverOnLeave = -1

    /// Seconds before a copied secret leaves the clipboard (as on the desktop: 10–90). Read from any thread.
    nonisolated static var clipboardSeconds: Int {
        get { Shared.defaults.object(forKey: "clipboard_seconds") as? Int ?? Int(settingChoices.clipboardSeconds) }
        set { Shared.defaults.set(newValue, forKey: "clipboard_seconds") }
    }

    /// Seconds before a shown password is hidden again (10–60).
    nonisolated static var revealSeconds: Int {
        get { Shared.defaults.object(forKey: "reveal_seconds") as? Int ?? Int(settingChoices.revealSeconds) }
        set { Shared.defaults.set(newValue, forKey: "reveal_seconds") }
    }

    /// "Download missing icons from sites", as on the desktop (off until turned on): logins without an icon get one
    /// from their own site, never from an icon service.
    var fetchSiteIcons: Bool {
        get { defaults.bool(forKey: "fetch_site_icons") }
        set {
            defaults.set(newValue, forKey: "fetch_site_icons")
            objectWillChange.send()
            if newValue { siteIconsSoon() } else { KeycoveCore.stopSiteIcons() }
        }
    }

    /// Minutes; 0 ("only when left or by hand") last.
    static let lockOptions = settingChoices.autoLockChoices.map { Int($0) }
    static let clipboardOptions = settingChoices.clipboardChoices.map { Int($0) }
    static let revealOptions = settingChoices.revealChoices.map { Int($0) }
    /// Seconds; `neverOnLeave` (-1) last.
    static let leaveOptions = settingChoices.lockOnLeaveChoices.map { Int($0) }

    /// When the app went to the background; checked on the way back.
    private var leftAt: Date?

    private init() {
        // The iPhone locking (with a passcode set) locks the vault at once, whatever the delay above.
        NotificationCenter.default.addObserver(
            forName: UIApplication.protectedDataWillBecomeUnavailableNotification, object: nil, queue: .main
        ) { _ in
            MainActor.assumeIsolated {
                let session = Session.shared
                if session.state == .unlocked, KeycoveCore.shouldLock(policy: session.policy, event: .screenOff) {
                    session.lockNow()
                }
            }
        }
    }

    /// The lock rules as set, for the core to decide by (the same rules on every app). The iPhone locking always locks
    /// the vault: `withScreen` is on.
    private var policy: LockPolicy {
        LockPolicy(
            idleMinutes: UInt32(clamping: lockMinutes),
            leaveSeconds: Int32(clamping: lockOnLeaveSeconds),
            withScreen: true
        )
    }

    /// The app went to the background.
    func didLeave() {
        guard state == .unlocked else { return }
        if KeycoveCore.shouldLock(policy: policy, event: .left(seconds: 0)) {
            lockNow()
        } else {
            leftAt = Date()
        }
    }

    /// The app is coming back (before anything shows): locks if it was away as long as the delay or longer.
    func willReturn() {
        defer { leftAt = nil }
        guard let leftAt, state == .unlocked else { return }
        let away = UInt64(max(0, Date().timeIntervalSince(leftAt)))
        if KeycoveCore.shouldLock(policy: policy, event: .left(seconds: away)) { lockNow() }
    }

    /// Once at launch.
    func start() {
        Shared.startVault()
        refresh()
        // Starts WatchConnectivity at launch, so the Apple Watch is caught up as soon as it can be.
        WatchSync.shared.update()
    }

    /// Reads the state from the library again (after creating, joining or unlocking, or on return to the app).
    func refresh() {
        guard !holdRefresh else { return }
        let next: VaultState = KeycoveCore.isUnlocked() ? .unlocked : (KeycoveCore.hasVault() ? .locked : .none)
        if next != state { state = next }
        if next == .unlocked {
            if let notice = KeycoveCore.takeRollbackNotice() { olderVault = notice }
            // The profile list learns which vault this profile holds (made, joined or swapped), for the others' sync.
            ProfileList.shared.noteVault()
            // What this iPhone kept in plain text before the core kept it goes there, once: the never-save list (into
            // the vault, synced), the folded tags (sealed per profile) and the generator's choices.
            Shared.moveNeverSaveIntoVault()
            _ = HomeTagFold.read()
            Shared.moveGeneratorOptions()
            reload()
            GeneratorKept.shared.load()
            touch()
            Biometric.enroll()
            CloudSync.shared.soon()
        } else {
            TotpCache.clear()
            HomeTagFold.clear()
            // The generator's history holds passwords: none stays in memory with the vault locked.
            GeneratorKept.shared.empty()
            archived = []
            all = []
            // A locked vault offers nothing to fill; a removed one must not leave names behind.
            if next == .none {
                AutofillIdentities.clear()
                // A removed vault clears the Apple Watch too.
                WatchSync.shared.update()
                // And its renewal notifications. (A locked one keeps them: they come with the vault locked.)
                RenewalNotifications.shared.clear()
            }
        }
        // Screen recording protection as this vault's allowance has it: always on while locked ("until lock" ends here).
        ScreenCapture.shared.reapply()
    }

    /// The list again, after an item changed (this also asks for a sync soon; `quiet` after a sync merged).
    func reload(quiet: Bool = false) {
        if !quiet { CloudSync.shared.soon() }
        TotpCache.clear()
        let items = (try? KeycoveCore.items()) ?? []
        // Before `all`: what `all` sets off (home's places and counts) finds the archive already up to date.
        archived = items.filter(\.archived)
        all = items.filter { !$0.archived }
        // The lists' site icons, decoded off the main thread before their rows ask.
        HomeSiteIcons.prepare(all)
        // The system's AutoFill list of logins follows the vault.
        AutofillIdentities.refresh()
        // The names in Spotlight, when turned on.
        SpotlightIndex.refresh(items: all)
        // And the Apple Watch's codes (sent only when they changed).
        WatchSync.shared.update()
        siteIconsSoon()
        // The renewal notifications follow the reminders (saved, renewed, moved, synced), worked out a moment later.
        RenewalNotifications.shared.scheduleSoon()
    }

    /// With `fetchSiteIcons` on, asks the sites of logins without an icon for one, off the main thread (the library
    /// runs one round at a time and blocks on the network); the list is read again when icons arrived.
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

    /// A value of item `id` was copied: its "last used" moves quietly ("last changed" stays), as filling it does.
    func recordUse(_ id: String) {
        do {
            try KeycoveCore.recordUse(id: id)
        } catch {
            return
        }
        reload(quiet: true)
    }

    /// Counts as use: the idle lock starts again.
    func touch() {
        lockTask?.cancel()
        let minutes = lockMinutes
        guard minutes > 0, KeycoveCore.isUnlocked() else { return }
        lockTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(minutes) * 60 * 1_000_000_000)
            if !Task.isCancelled { self?.lockNow() }
        }
    }

    func lockNow() {
        lockTask?.cancel()
        CloudSync.shared.beforeLock()
        KeycoveCore.lock()
        refresh()
    }

    /// Runs slow vault work (key derivation, files) off the main thread.
    /// (The vault's types are plain values; Swift 5 mode does not ask them to be `Sendable`.)
    nonisolated func work<T>(_ block: @escaping () throws -> T) async throws -> T {
        try await Task.detached(priority: .userInitiated) { try block() }.value
    }
}
