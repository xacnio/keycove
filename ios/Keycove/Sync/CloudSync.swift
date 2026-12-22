// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation
import UIKit
import KeycoveCore

/// Drives the shared Rust `SyncEngine`; this class decides when to sync and shows status.
/// Rounds run only while unlocked. Each profile has its own engine state (`SyncKeys`).
/// Threading: engine calls run on one serial queue (`SyncWorker`), never main or the Swift pool. Main-thread
/// callbacks hop and wait; safe because main never waits on the queue while it has work (`SyncWorker.idle`).
@MainActor
final class CloudSync: ObservableObject {
    static let shared = CloudSync()

    struct Status: Equatable {
        var provider: CloudProvider?
        var email = ""
        var busy = false
        /// Milliseconds since 1970; 0 = never.
        var lastSync: Int64 = 0
        var error: String?
        /// Session ended or no store left: sign in again from settings.
        var needsSignIn = false
        var connected: Bool { provider != nil }
        /// Newest first; rounds stop until the user picks one.
        var conflict: [OtherVault] = []
    }

    @Published private(set) var status: Status

    /// Attachments moving: the core's localized text and progress. nil while none move.
    @Published private(set) var progress: SyncProgressView?

    var connected: Bool { status.connected }

    private var watch: Task<Void, Never>?
    private var watching = 0

    /// Debounce so a burst of edits goes up once; same on every app.
    private static let soonSeconds = Double(KeycoveCore.syncTiming().settleSeconds)

    private var worker: SyncWorker
    private var scheduled: Task<Void, Never>?
    /// Bumped on connect and disconnect so stale round reports are dropped.
    private var generation = 0

    private init() {
        SyncKeys.migrate()
        let restored = CloudSync.restore()
        worker = restored.worker
        status = restored.status
    }

    private static func restore() -> (worker: SyncWorker, status: Status) {
        let provider = SyncKeys.provider
        let email = SyncKeys.account
        let worker = SyncWorker(state: SyncKeys.state, look: LookBridge())
        // Nothing runs on the sync queue yet, so `now` is safe.
        let lastSync = worker.now { $0.lastSync() } ?? 0
        if let provider {
            let siblings = ProfileList.siblingVaults()
            let icloudUser = SyncKeys.icloudUser
            let icloudKey = Shared.scoped("sync_icloud_user")
            // Resume from kept state, no new connection. A session that can't resume
            // surfaces as "sign in again" via `roundReport`.
            worker.post { engine in
                if provider == .icloud {
                    engine.resume(store: CloudKitStore(user: icloudUser) { Shared.defaults.set($0, forKey: icloudKey) })
                } else if let store = try? provider.store(email: email) {
                    engine.resume(store: store)
                } else {
                    engine.signedOutOf(provider: provider.sync)
                }
                engine.keepAlongside(others: siblings)
            }
        }
        return (worker, Status(provider: provider, email: email, lastSync: lastSync))
    }

    /// Waits until the active profile's sync work is done, without blocking main (its callbacks may need it).
    func drain() async {
        _ = try? await worker.run { _ in }
    }

    /// After `drain`: switches to the new profile's engine; stale round reports are dropped.
    func profileChanged() {
        scheduled?.cancel()
        generation += 1
        endProgress()
        let restored = Self.restore()
        worker = restored.worker
        status = restored.status
    }

    // MARK: Scheduling

    func soon() {
        guard connected else { return }
        schedule(after: Self.soonSeconds)
    }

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
        // Keep this profile's engine even if the profile changes meanwhile.
        let worker = self.worker
        let siblings = ProfileList.siblingVaults()
        // Name and colour label the vault in the account (shown masked when joining); read per round.
        let profile = ProfileList.shared.active
        let label = (name: profile.name, color: profile.color)
        watchProgress(worker)
        // `roundReport` never fails: it keeps sibling vaults, words errors as every app does and picks
        // the next delay (usual, shorter after a failure, none while the user must act).
        let report = try? await worker.run { engine -> SyncRoundReport in
            engine.setProfileLabel(name: label.name, color: label.color)
            return engine.roundReport(siblings: siblings)
        }
        // Connected or disconnected meanwhile: keep that status.
        guard started == generation else { return }
        progressDone()
        status.busy = false
        scheduled?.cancel()
        guard let report else {
            // The queue's work failed: retry after the usual short wait so syncing doesn't stop.
            if KeycoveCore.isUnlocked() { schedule(after: Double(KeycoveCore.syncTiming().retrySeconds)) }
            return
        }
        if !report.conflict.isEmpty { status.conflict = report.conflict }
        if report.reload { Session.shared.reload(quiet: true) }
        if report.prefsChanged {
            GeneratorKept.shared.load()
            HomeTagIcons.shared.changed()
            HomeListOrders.shared.changed()
        }
        if let lastSync = report.lastSync { status.lastSync = lastSync }
        status.error = report.forgetAccount && status.provider == .icloud ? L("ios_sync_other_icloud") : report.error
        // Only Google's kept session is dropped; iCloud keeps none and returns once the device signs in.
        let google = status.provider == .google
        status.needsSignIn = report.needsSignIn
        if report.forgetSession && google {
            SyncKeys.clearRefreshToken()
            GoogleAuth.shared.forgetAccess()
        }
        if report.passwordChanged, let notice = report.notice { Toaster.shared.show(notice) }
        if KeycoveCore.isUnlocked(), let wait = report.nextIn { schedule(after: Double(wait)) }
    }

    /// Uploads a changed snapshot before locking, once a round has checked for another vault.
    func beforeLock() {
        scheduled?.cancel()
        // A queued job may wait on main: never block here. A running round or the next one uploads instead.
        guard connected, KeycoveCore.isUnlocked(), status.conflict.isEmpty, worker.idle else { return }
        guard let pending = try? worker.now({ try $0.prepareFlush() }) else { return }
        var task = UIBackgroundTaskIdentifier.invalid
        task = UIApplication.shared.beginBackgroundTask(withName: "keycove-sync") {
            UIApplication.shared.endBackgroundTask(task)
        }
        let started = generation
        watchProgress(worker)
        worker.post { _ in
            // Works while locked; on failure the next round uploads.
            try? pending.send()
            Task { @MainActor in
                UIApplication.shared.endBackgroundTask(task)
                // Unless a connect, disconnect or profile switch ended it meanwhile.
                if started == CloudSync.shared.generation { CloudSync.shared.progressDone() }
            }
        }
    }

    // MARK: Progress

    /// Polls engine progress about 4×/s until `progressDone`. The engine answers from any thread
    /// even mid-round; only changes are published.
    private func watchProgress(_ worker: SyncWorker) {
        watching += 1
        guard watch == nil else { return }
        watch = Task.detached(priority: .utility) {
            while !Task.isCancelled {
                let seen = worker.progress()
                await MainActor.run {
                    guard !Task.isCancelled else { return }
                    let sync = CloudSync.shared
                    if sync.progress != seen { sync.progress = seen }
                }
                try? await Task.sleep(nanoseconds: 250_000_000)
            }
        }
    }

    private func progressDone() {
        watching = max(0, watching - 1)
        if watching == 0 { endProgress() }
    }

    /// Stops polling regardless of running jobs (connect, disconnect, profile switch).
    private func endProgress() {
        watching = 0
        watch?.cancel()
        watch = nil
        progress = nil
    }

    // MARK: Connecting

    /// Throws `CancellationError` when the user backs out, else an error with a message.
    func signInToGoogle() async throws -> String {
        try await GoogleAuth.shared.signIn()
    }

    /// Disconnects any other provider first, then syncs at once. Returns an error message, or nil.
    func connect(_ provider: CloudProvider) async -> String? {
        let old = status.provider
        let email: String
        var icloudUser: String?
        let siblings = ProfileList.siblingVaults()
        do {
            if provider == .icloud {
                try await CloudKitStore.checkAccount()
                icloudUser = try await CloudKitStore.userHash()
            }
            let user = icloudUser
            email = try await worker.run { engine in
                // Fetching the address also proves the access works.
                let store: RemoteStore = provider == .icloud ? CloudKitStore(user: user) : try provider.store(email: nil)
                if old != nil && old != provider { engine.disconnect() }
                engine.connect(store: store)
                // A new connection keeps sibling vaults alongside again.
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
        SyncKeys.icloudUser = icloudUser
        status = Status(provider: provider, email: email)
        now()
        return nil
    }

    func disconnect() {
        scheduled?.cancel()
        generation += 1
        endProgress()
        let was = status.provider
        SyncKeys.provider = nil
        SyncKeys.account = ""
        SyncKeys.icloudUser = nil
        status = Status()
        worker.post { $0.disconnect() }
        // Also drops the refresh token (the store revokes with an access token, when it has one).
        if was == .google { Task { await GoogleAuth.shared.revokeAndForget() } }
    }

    /// Deletes this vault's files (all devices' copies, look, picture) from the account, then stops
    /// syncing so the next round doesn't upload it again. Returns an error message, or nil.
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

    /// Every vault in the account, most recently synced first. Setup tries each with the given
    /// credentials (an account can hold several after a reset). Google needs sign-in first.
    func findVaults(_ provider: CloudProvider) async throws -> [FoundVault] {
        if provider == .icloud { try await CloudKitStore.checkAccount() }
        // Lookup only: no address needed.
        return try await worker.run { _ in try KeycoveCore.findVaults(store: try provider.store(email: "")) }
    }

    func joined(_ provider: CloudProvider) {
        Task { _ = await connect(provider) }
    }

    // MARK: Another vault in the account

    /// Deletes the other vaults' files, then sync resumes. Returns an error message, or nil.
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

    /// Other vaults (e.g. another profile's) stay beside this one; sync stops treating them as conflicts.
    func keepBoth() {
        let others = status.conflict.map(\.vaultId)
        guard connected, !others.isEmpty else { return }
        worker.post { $0.keepAlongside(others: others) }
        status.conflict = []
        now()
    }

    /// Opens the newest other vault with its credentials, deletes this vault's files, then swaps them here.
    /// Returns an error message, or nil once the other vault is open.
    func useOtherVault(password: Data, secretKey: String?) async -> String? {
        guard let other = status.conflict.first?.vaultId, connected else { return L("conflict_gone") }
        do {
            if let secretKey {
                try await worker.run { try $0.useOtherVault(other: other, password: password, secretKey: secretKey) }
            } else {
                try await worker.run { try $0.useOtherVaultPasswordOnly(other: other, password: password) }
            }
            try KeycoveCore.finishVaultReplacement()
        } catch {
            return describe(error)
        }
        // The other vault is used from now on; the biometric key was for the old one.
        if let secretKey { Keys.saveSecretKey(secretKey) } else { Keys.clearSecretKey() }
        Keys.clearBiometric()
        _ = Biometric.passwordGiven(fresh: true)
        status.conflict = []
        Session.shared.refresh()
        return nil
    }
}

private final class SyncWorker: @unchecked Sendable {
    private let queue = DispatchQueue(label: "dev.xacnio.keycove.sync", qos: .utility)
    private let engine: SyncEngine
    private let lock = NSLock()
    private var jobs = 0

    init(state: Data?, look: LookHost) {
        engine = SyncEngine(state: state, look: look)
    }

    /// Read straight from the engine, not via the queue (a round holds it). Never waits; any thread.
    func progress() -> SyncProgressView? {
        engine.progress()
    }

    /// Nothing queued or running: `now` returns at once.
    var idle: Bool {
        lock.lock()
        defer { lock.unlock() }
        return jobs == 0
    }

    func run<T>(_ work: @escaping (SyncEngine) throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            post { engine in continuation.resume(with: Result { try work(engine) }) }
        }
    }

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

    /// Blocks: only when `idle` (nothing queued can wait on the caller) and only for calls
    /// that touch neither the network nor the main thread.
    func now<T>(_ work: (SyncEngine) throws -> T) rethrows -> T {
        try queue.sync {
            let result = try work(engine)
            SyncKeys.state = engine.state()
            return result
        }
    }
}

/// Called on the sync queue; each call hops to main and waits.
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
