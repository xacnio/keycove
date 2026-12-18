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
    /// Every live item, sorted by title.
    @Published private(set) var all: [Item] = []

    /// Set while a screen must stay up although the vault is already open (the new vault's Secret Key, shown once):
    /// `refresh()` leaves the state alone until it is cleared.
    var holdRefresh = false

    private var lockTask: Task<Void, Never>?
    private var defaults: UserDefaults { Shared.defaults }

    /// Minutes without use before locking; 0 locks only when the app is left or by hand.
    var lockMinutes: Int {
        get { defaults.object(forKey: "lock_minutes") as? Int ?? 5 }
        set {
            defaults.set(newValue, forKey: "lock_minutes")
            objectWillChange.send()
            touch()
        }
    }

    /// Seconds after leaving the app before the vault locks: 0 at once, `Session.neverOnLeave` only by the other
    /// rules (idle time, the iPhone locking, by hand). A quick trip to another app (to copy a code) asks nothing.
    /// Before this setting there was an on/off switch (`lock_with_screen`): off becomes "never", on the default.
    var lockOnLeaveSeconds: Int {
        get {
            if let seconds = defaults.object(forKey: "lock_on_leave_seconds") as? Int { return seconds }
            if defaults.object(forKey: "lock_with_screen") as? Bool == false { return Self.neverOnLeave }
            return 60
        }
        set {
            defaults.set(newValue, forKey: "lock_on_leave_seconds")
            objectWillChange.send()
        }
    }

    static let neverOnLeave = -1
    static let leaveOptions = [0, 30, 60, 300, neverOnLeave]

    /// When the app went to the background; checked on the way back.
    private var leftAt: Date?

    private init() {
        // The iPhone locking (with a passcode set) locks the vault at once, whatever the delay above.
        NotificationCenter.default.addObserver(
            forName: UIApplication.protectedDataWillBecomeUnavailableNotification, object: nil, queue: .main
        ) { _ in
            MainActor.assumeIsolated {
                let session = Session.shared
                if session.state == .unlocked { session.lockNow() }
            }
        }
    }

    /// The app went to the background.
    func didLeave() {
        guard state == .unlocked else { return }
        if lockOnLeaveSeconds == 0 {
            lockNow()
        } else {
            leftAt = Date()
        }
    }

    /// The app is coming back (before anything shows): locks if it was away longer than the delay.
    func willReturn() {
        defer { leftAt = nil }
        guard let leftAt, state == .unlocked else { return }
        let seconds = lockOnLeaveSeconds
        if seconds != Self.neverOnLeave, Date().timeIntervalSince(leftAt) >= Double(seconds) { lockNow() }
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
            reload()
            touch()
            Biometric.enroll()
            CloudSync.shared.soon()
        } else {
            TotpCache.clear()
            all = []
            // A locked vault offers nothing to fill; a removed one must not leave names behind.
            if next == .none {
                AutofillIdentities.clear()
                // A removed vault clears the Apple Watch too.
                WatchSync.shared.update()
            }
        }
    }

    /// The list again, after an item changed (this also asks for a sync soon; `quiet` after a sync merged).
    func reload(quiet: Bool = false) {
        if !quiet { CloudSync.shared.soon() }
        TotpCache.clear()
        all = (try? KeycoveCore.items()) ?? []
        // The lists' site icons, decoded off the main thread before their rows ask.
        HomeSiteIcons.prepare(all)
        // The system's AutoFill list of logins follows the vault.
        AutofillIdentities.refresh(items: all)
        // And the Apple Watch's codes (sent only when they changed).
        WatchSync.shared.update()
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
