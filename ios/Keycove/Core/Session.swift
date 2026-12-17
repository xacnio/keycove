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

    /// Lock when the app goes to the background.
    var lockWithScreen: Bool {
        get { defaults.object(forKey: "lock_with_screen") as? Bool ?? true }
        set {
            defaults.set(newValue, forKey: "lock_with_screen")
            objectWillChange.send()
        }
    }

    private init() {}

    /// Once at launch.
    func start() {
        Shared.startVault()
        refresh()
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
            all = []
            // A locked vault offers nothing to fill; a removed one must not leave names behind.
            if next == .none { AutofillIdentities.clear() }
        }
    }

    /// The list again, after an item changed (this also asks for a sync soon; `quiet` after a sync merged).
    func reload(quiet: Bool = false) {
        if !quiet { CloudSync.shared.soon() }
        all = (try? KeycoveCore.items()) ?? []
        // The system's AutoFill list of logins follows the vault.
        AutofillIdentities.refresh(items: all)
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
