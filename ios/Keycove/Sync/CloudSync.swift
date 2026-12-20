import Foundation
import UIKit
import KeycoveCore

/// Keeps the vault in step with the cloud (Google Drive or iCloud, docs/sync.md): the same files as the desktop and Android,
/// through the same engine, `SyncEngine` from the Rust library. A round lists the account, merges the other devices' newer
/// snapshots, uploads this one's when it changed, and syncs the look; this class only decides when, and shows how it went.
///
/// Rounds run only while the vault is open (a snapshot needs the vault key): when it opens, a few seconds after a change,
/// every few minutes while open, and right before it locks.
///
/// Each profile syncs on its own, with its own provider and engine state (`SyncKeys`); switching starts the next profile's
/// engine once the last one's work is done (`drain`, `profileChanged`). The other profiles' vaults may live in the same
/// account: every round keeps them alongside, so it doesn't stop for them as for a stranger's vault.
///
/// Threading: the engine blocks, and so do the stores and the look it calls back into. Every engine call runs on one serial
/// queue of its own (`SyncWorker`), never on the main thread nor in Swift concurrency's pool. Callbacks that need the main
/// thread (the look, Google's tokens) hop to it and wait, which is safe because the main thread never waits for the sync
/// queue while it has work (`SyncWorker.idle`).
@MainActor
final class CloudSync: ObservableObject {
    static let shared = CloudSync()

    struct Status: Equatable {
        /// Where this device syncs; nil = not syncing.
        var provider: CloudProvider?
        /// The Google account's address (iCloud has none to show).
        var email = ""
        var busy = false
        /// Milliseconds since 1970; 0 = never.
        var lastSync: Int64 = 0
        var error: String?
        /// The session ended (Google's access, the iCloud account) or no store is left: sign in again from the settings.
        var needsSignIn = false
        var connected: Bool { provider != nil }
        /// Other vaults in the account, newest first: rounds stop until the person picks which one stays.
        var conflict: [OtherVault] = []
    }

    @Published private(set) var status: Status

    /// The attachments a round (or the upload before locking) is moving, while it does: the core's words, already in the
    /// person's language, and how far it got. nil while none move.
    @Published private(set) var progress: SyncProgressView?

    var connected: Bool { status.connected }

    /// Polls the engine's progress while jobs that may move attachments run (`watchProgress`); how many of them still do.
    private var watch: Task<Void, Never>?
    private var watching = 0

    /// How long a change waits before a round sends it (a burst of edits goes up once), the same on every app.
    private static let soonSeconds = Double(KeycoveCore.syncTiming().settleSeconds)

    private var worker: SyncWorker
    private var scheduled: Task<Void, Never>?
    /// Bumped by every connect and disconnect: what a round started before reports is dropped.
    private var generation = 0

    private init() {
        SyncKeys.migrate()
        let restored = CloudSync.restore()
        worker = restored.worker
        status = restored.status
    }

    /// The sync of the profile in use, as it was left: its engine state, provider and account.
    private static func restore() -> (worker: SyncWorker, status: Status) {
        let provider = SyncKeys.provider
        let email = SyncKeys.account
        let worker = SyncWorker(state: SyncKeys.state, look: LookBridge())
        // Nothing runs on the sync queue yet.
        let lastSync = worker.now { $0.lastSync() } ?? 0
        if let provider {
            let siblings = ProfileList.siblingVaults()
            // Going on from the kept state: no new connection (a Google store with its address needs no network). A session
            // that can't be taken up again is the engine's to tell: its rounds then say "sign in again" (`roundReport`).
            worker.post { engine in
                if let store = try? provider.store(email: email) {
                    engine.resume(store: store)
                } else {
                    engine.signedOutOf(provider: provider.sync)
                }
                engine.keepAlongside(others: siblings)
            }
        }
        return (worker, Status(provider: provider, email: email, lastSync: lastSync))
    }

    /// Waits until nothing of the profile in use is left on the sync queue (an upload before locking, a round under way),
    /// without blocking the main thread, which their callbacks may need.
    func drain() async {
        _ = try? await worker.run { _ in }
    }

    /// Another profile is in use (after `drain`): its own engine, provider and status from now on. What a round of the last
    /// one still reports is dropped.
    func profileChanged() {
        scheduled?.cancel()
        generation += 1
        endProgress()
        let restored = Self.restore()
        worker = restored.worker
        status = restored.status
    }

    // MARK: Scheduling

    /// Something changed: sync in a moment (debounced).
    func soon() {
        guard connected else { return }
        schedule(after: Self.soonSeconds)
    }

    /// Sync right now (the "Sync now" button).
    func now() {
        scheduled?.cancel()
        start()
    }

    private func schedule(after seconds: Double) {
        scheduled?.cancel()
        scheduled = Task { [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(seconds * 1_000_000_000))
            guard !Task.isCancelled else { return }
            self?.start()
        }
    }

    private func start() {
        guard connected, KeycoveCore.isUnlocked(), !status.busy, status.conflict.isEmpty else { return }
        status.busy = true
        Task { await runRound() }
    }

    private func runRound() async {
        let started = generation
        // This profile's engine throughout, even if another profile comes into use meanwhile.
        let worker = self.worker
        // Read for each round: a profile may have been added or joined a vault since.
        let siblings = ProfileList.siblingVaults()
        // The profile's name and colour, read for each round too (it may have been renamed or recoloured): the vault's label
        // in the account, which a device joining from it shows masked to tell the vaults apart. A change goes up this round.
        let profile = ProfileList.shared.active
        let label = (name: profile.name, color: profile.color)
        watchProgress(worker)
        // One round and what it means, by the rules every app shares (`roundReport`, which never fails): the other
        // profiles' vaults in this account are kept alongside (not a conflict), a failure is told in the same words on
        // every app (none when the vault locked meanwhile), and it says when the next round goes: the usual wait after one
        // that went through, a shorter one after a failure, at once after finding only this device's profiles, none while
        // the person must act first (signed out, another vault in the account).
        let report = try? await worker.run { engine -> SyncRoundReport in
            engine.setProfileLabel(name: label.name, color: label.color)
            return engine.roundReport(siblings: siblings)
        }
        // Disconnected or connected again meanwhile: that status is the one to keep (and the progress was ended then).
        guard started == generation else { return }
        progressDone()
        status.busy = false
        scheduled?.cancel()
        guard let report else {
            // The round never ran to its report (the sync queue's work failed): try again after the usual short wait, as
            // after a failure, so syncing doesn't stop here.
            if KeycoveCore.isUnlocked() { schedule(after: Double(KeycoveCore.syncTiming().retrySeconds)) }
            return
        }
        if !report.conflict.isEmpty { status.conflict = report.conflict }
        if report.reload { Session.shared.reload(quiet: true) }
        // Another device changed the vault's settings: the generator's history and templates are read again, and the
        // tags' icons and the lists' orders (Favorites, tags).
        if report.prefsChanged {
            GeneratorKept.shared.load()
            HomeTagIcons.shared.changed()
            HomeListOrders.shared.changed()
        }
        if let lastSync = report.lastSync { status.lastSync = lastSync }
        // The core's words, also for a session that ended or no store at all ("Your … session expired", "Sign in again").
        status.error = report.error
        // Any provider whose session ended is signed in to again from the settings. Only Google's kept session is
        // dropped (it no longer works); iCloud keeps none, and comes back once the device is signed in.
        let google = status.provider == .google
        status.needsSignIn = report.needsSignIn
        if report.forgetSession && google {
            SyncKeys.clearRefreshToken()
            GoogleAuth.shared.forgetAccess()
        }
        // "The master password changed on another device": the next unlock needs the new one.
        if report.passwordChanged, let notice = report.notice { Toaster.shared.show(notice) }
        if KeycoveCore.isUnlocked(), let wait = report.nextIn { schedule(after: Double(wait)) }
    }

    /// Uploads this phone's snapshot before the vault locks, if it changed since the last one and a round has checked the
    /// account for another vault in this run. Call it while the vault is still unlocked.
    func beforeLock() {
        scheduled?.cancel()
        // A job on the sync queue may be waiting for the main thread: never wait for it here. A round under way uploads
        // the snapshot itself, or the next one after unlocking does.
        guard connected, KeycoveCore.isUnlocked(), status.conflict.isEmpty, worker.idle else { return }
        guard let pending = try? worker.now({ try $0.prepareFlush() }) else { return }
        // The app may be on its way to the background: ask for the few seconds the upload needs.
        var task = UIBackgroundTaskIdentifier.invalid
        task = UIApplication.shared.beginBackgroundTask(withName: "keycove-sync") {
            UIApplication.shared.endBackgroundTask(task)
        }
        let started = generation
        watchProgress(worker)
        worker.post { _ in
            // Works with the vault locked; on failure the next round uploads it.
            try? pending.send()
            Task { @MainActor in
                UIApplication.shared.endBackgroundTask(task)
                // Unless a connect, disconnect or profile switch ended the progress meanwhile.
                if started == CloudSync.shared.generation { CloudSync.shared.progressDone() }
            }
        }
    }

    // MARK: Progress

    /// Shows the engine's progress (`progress`) from now until the matching `progressDone`, polling it about four times a
    /// second. The engine answers at once from any thread, even while a round holds the sync queue; it is still asked off
    /// the main actor, and only what changed is published.
    private func watchProgress(_ worker: SyncWorker) {
        watching += 1
        guard watch == nil else { return }
        watch = Task.detached(priority: .utility) {
            while !Task.isCancelled {
                let seen = worker.progress()
                await MainActor.run {
                    // Ended meanwhile: what this poll read is stale.
                    guard !Task.isCancelled else { return }
                    let sync = CloudSync.shared
                    if sync.progress != seen { sync.progress = seen }
                }
                try? await Task.sleep(nanoseconds: 250_000_000)
            }
        }
    }

    /// A job `watchProgress` was called for ended: once none is left, the polling stops and the progress goes.
    private func progressDone() {
        watching = max(0, watching - 1)
        if watching == 0 { endProgress() }
    }

    /// Stops polling and drops the progress, whatever still runs: a connect, disconnect or profile switch (whose rounds no
    /// longer report here).
    private func endProgress() {
        watching = 0
        watch?.cancel()
        watch = nil
        progress = nil
    }

    // MARK: Connecting

    /// Shows Google's sign-in sheet and returns an access token. Throws `CancellationError` when the person backs out (nothing
    /// to show), or an error with a message to show.
    func signInToGoogle() async throws -> String {
        try await GoogleAuth.shared.signIn()
    }

    /// Syncs through `provider` from now on (Google after its sign-in sheet; iCloud needs the device's account) and syncs at
    /// once, as a new connection. Another provider this device used is disconnected first. Returns an error message, or nil.
    func connect(_ provider: CloudProvider) async -> String? {
        let old = status.provider
        let email: String
        let siblings = ProfileList.siblingVaults()
        do {
            if provider == .icloud { try await CloudKitStore.checkAccount() }
            email = try await worker.run { engine in
                // Google: asks for the account's address, which also proves the access works.
                let store = try provider.store(email: nil)
                // Withdraws Google's access when leaving it.
                if old != nil && old != provider { engine.disconnect() }
                engine.connect(store: store)
                // A new connection starts from a clean state: the other profiles' vaults are kept alongside again.
                engine.keepAlongside(others: siblings)
                return store.account()
            }
        } catch {
            return describe(error)
        }
        if old == .google && provider != .google { Task { await GoogleAuth.shared.revokeAndForget() } }
        generation += 1
        endProgress()
        SyncKeys.provider = provider
        SyncKeys.account = email
        status = Status(provider: provider, email: email)
        now()
        return nil
    }

    /// Stops syncing and forgets the provider (Google's access is withdrawn).
    func disconnect() {
        scheduled?.cancel()
        generation += 1
        endProgress()
        let was = status.provider
        SyncKeys.provider = nil
        SyncKeys.account = ""
        status = Status()
        worker.post { $0.disconnect() }
        // Drops the refresh token too (the engine's store revokes with an access token, when it gets one).
        if was == .google { Task { await GoogleAuth.shared.revokeAndForget() } }
    }

    /// Deletes this vault's files (every device's copy, the look and the picture) from the provider's account, so no device
    /// can join or restore it from there, then stops syncing (the next round would put this device's copy back).
    /// Returns an error message, or nil.
    func removeCloudCopy() async -> String? {
        guard connected else { return nil }
        scheduled?.cancel()
        do {
            try await worker.run { try $0.removeCloudCopy() }
        } catch {
            return describe(error)
        }
        disconnect()
        return nil
    }

    /// Every vault in the provider's account with its newest snapshot, the most recently synced first. An account can hold
    /// more than one (a vault made again after a reset): setting up tries each with the credentials given, so the one they
    /// open is taken. Google needs its sign-in first.
    func findVaults(_ provider: CloudProvider) async throws -> [FoundVault] {
        if provider == .icloud { try await CloudKitStore.checkAccount() }
        // No address needed: this store only looks.
        return try await worker.run { _ in try KeycoveCore.findVaults(store: try provider.store(email: "")) }
    }

    /// After joining a vault found in a provider: keep syncing with it.
    func joined(_ provider: CloudProvider) {
        Task { _ = await connect(provider) }
    }

    // MARK: Another vault in the account

    /// Keeps this vault: the other vaults' files leave the provider, then sync goes on. Returns an error message, or nil.
    func keepThisVault() async -> String? {
        let others = status.conflict.map(\.vaultId)
        guard connected, !others.isEmpty else { return L("conflict_gone") }
        do {
            try await worker.run { try $0.keepThisVault(others: others) }
        } catch {
            return describe(error)
        }
        status.conflict = []
        now()
        return nil
    }

    /// Keeps both: the other vaults stay in the account next to this one (another profile's, on this device or elsewhere) and
    /// sync goes on, no longer stopping for them.
    func keepBoth() {
        let others = status.conflict.map(\.vaultId)
        guard connected, !others.isEmpty else { return }
        worker.post { $0.keepAlongside(others: others) }
        status.conflict = []
        now()
    }

    /// Takes the newest other vault in this one's place: the engine opens it with its master password and Secret Key first,
    /// then removes this vault's files from the provider; then the vaults are swapped here. Returns an error message, or nil
    /// once the other vault is open here.
    func useOtherVault(password: Data, secretKey: String?) async -> String? {
        guard let other = status.conflict.first?.vaultId, connected else { return L("conflict_gone") }
        do {
            // A two-secret vault needs its key; a password-only one opens with the password alone.
            if let secretKey {
                try await worker.run { try $0.useOtherVault(other: other, password: password, secretKey: secretKey) }
            } else {
                try await worker.run { try $0.useOtherVaultPasswordOnly(other: other, password: password) }
            }
            try KeycoveCore.finishVaultReplacement()
        } catch {
            return describe(error)
        }
        // The other vault opens from now on; the biometric key was for this one.
        if let secretKey { Keys.saveSecretKey(secretKey) } else { Keys.clearSecretKey() }
        Keys.clearBiometric()
        status.conflict = []
        Session.shared.refresh()
        return nil
    }
}

/// The sync engine and the one serial queue every call to it runs on. The engine's state is kept after each call.
private final class SyncWorker: @unchecked Sendable {
    private let queue = DispatchQueue(label: "dev.xacnio.keycove.sync", qos: .utility)
    private let engine: SyncEngine
    private let lock = NSLock()
    /// Jobs posted and not finished.
    private var jobs = 0

    init(state: Data?, look: LookHost) {
        engine = SyncEngine(state: state, look: look)
    }

    /// Where the attachments of the running job are, or nil while none move: straight from the engine, not through the
    /// queue (a round holds it). Cheap, never waits for the round, safe from any thread.
    func progress() -> SyncProgressView? {
        engine.progress()
    }

    /// Nothing posted is waiting or running: `now` returns at once.
    var idle: Bool {
        lock.lock()
        defer { lock.unlock() }
        return jobs == 0
    }

    /// Runs `work` on the sync queue and waits for it without blocking the caller.
    func run<T>(_ work: @escaping (SyncEngine) throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            post { engine in continuation.resume(with: Result { try work(engine) }) }
        }
    }

    /// Runs `work` on the sync queue, later.
    func post(_ work: @escaping (SyncEngine) -> Void) {
        lock.lock()
        jobs += 1
        lock.unlock()
        queue.async { [self] in
            work(engine)
            SyncKeys.state = engine.state()
            lock.lock()
            jobs -= 1
            lock.unlock()
        }
    }

    /// Runs `work` on the sync queue and blocks for it: only when `idle` (nothing there can be waiting for the caller),
    /// and only for calls that don't reach the network or the main thread.
    func now<T>(_ work: (SyncEngine) throws -> T) rethrows -> T {
        try queue.sync {
            let result = try work(engine)
            SyncKeys.state = engine.state()
            return result
        }
    }
}

/// The app's look for the engine, which calls it on the sync queue: each call hops to the main thread and waits.
private final class LookBridge: LookHost, @unchecked Sendable {
    private func onMain<T: Sendable>(_ work: @MainActor () -> T) -> T {
        if Thread.isMainThread { return MainActor.assumeIsolated(work) }
        return DispatchQueue.main.sync { MainActor.assumeIsolated(work) }
    }

    func current() -> SyncLook? {
        onMain { Look.shared.syncLook }
    }

    func picture(name: String) -> Data? {
        onMain { Look.shared.pictureFile(name) }.flatMap { try? Data(contentsOf: $0) }
    }

    func savePicture(name: String, bytes: Data) -> Bool {
        onMain { Look.shared.savePicture(name: name, bytes: bytes) }
    }

    func adopt(look: SyncLook, pictureReady: Bool) {
        onMain { Look.shared.adopt(look, pictureReady: pictureReady) }
    }

    func markChanged(changedAt: Int64) {
        onMain { Look.shared.markChanged(changedAt) }
    }
}
