import Foundation
import UIKit
import KeycoveCore

/// Keeps the vault in step with the cloud (Google Drive): the same files as the desktop and Android. Each device keeps its sealed
/// snapshot as `kc-<vault id>-<device id>.kcsnap` in the hidden app folder, and a round trip merges the other devices' newer
/// snapshots and uploads this one's when it changed. The look travels next to them (`kc-<vault id>-look.kclook` and
/// `-picture.kcpic`), newest change wins.
///
/// Rounds run only while the vault is open (a snapshot needs the vault key): when it opens, a few seconds after a change,
/// every few minutes while open, and right before it locks.
@MainActor
final class CloudSync: ObservableObject {
    static let shared = CloudSync()

    struct Status: Equatable {
        var connected = false
        var email = ""
        var busy = false
        /// Milliseconds since 1970; 0 = never.
        var lastSync: Int64 = 0
        var error: String?
        /// Google wants the person to allow access again (from the settings).
        var needsSignIn = false
        /// Other vaults in the account: rounds stop until the person picks which one stays.
        var conflict: [OtherVault] = []
    }

    /// A different vault synced into the same account; the newest comes first in a list.
    struct OtherVault: Equatable {
        var id: String
        var devices: Int
        var modified: String
    }

    /// A vault found in the account while setting up: its newest snapshot.
    struct Found {
        var snapshot: Data
        var devices: Int
        /// ISO-8601, as Drive reports it.
        var modified: String
    }

    struct Unavailable: LocalizedError {
        var errorDescription: String? { "Sync is not available yet." }
    }

    private struct NeedsSignIn: Error {}

    private struct RoundFailure: LocalizedError {
        var message: String
        var errorDescription: String? { message }
    }

    @Published private(set) var status: Status

    var connected: Bool { status.connected }

    private static let snapshotSuffix = ".kcsnap"
    private static let lookLabel = "look"
    private static let pictureLabel = "picture"
    private static let soonSeconds = 4.0
    private static let everySeconds = 180.0

    private var scheduled: Task<Void, Never>?

    /// A round looked at the account since it was connected and found no other vault, so a copy may go up on its own
    /// (before the lock).
    private var checked = false

    private init() {
        status = Status(connected: SyncKeys.connected, email: SyncKeys.email, lastSync: SyncKeys.lastSync)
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
        var problem: String?
        do {
            try await round(retryToken: nil)
        } catch is NeedsSignIn {
            status.needsSignIn = true
            problem = L("drive_needs_sign_in")
        } catch let failed {
            problem = describe(failed)
        }
        let now = Int64(Date().timeIntervalSince1970 * 1000)
        if problem == nil {
            SyncKeys.lastSync = now
            status.lastSync = now
        }
        status.error = problem
        status.needsSignIn = status.needsSignIn && problem != nil
        status.busy = false
        scheduled?.cancel()
        if KeycoveCore.isUnlocked() { schedule(after: Self.everySeconds) }
    }

    /// Uploads this phone's snapshot before the vault locks, if it changed since the last one.
    func beforeLock() {
        scheduled?.cancel()
        guard connected, KeycoveCore.isUnlocked(), checked, status.conflict.isEmpty else { return }
        let bytes: Data
        let fingerprint: String
        let name: String
        do {
            fingerprint = try KeycoveCore.syncFingerprint().base64EncodedString()
            if fingerprint == SyncKeys.uploaded { return }
            bytes = try KeycoveCore.exportBackup()
            name = try ownName()
        } catch {
            return
        }
        // The app may be on its way to the background: ask for the few seconds the upload needs.
        var task = UIBackgroundTaskIdentifier.invalid
        task = UIApplication.shared.beginBackgroundTask(withName: "keycove-sync") {
            UIApplication.shared.endBackgroundTask(task)
        }
        Task {
            defer { UIApplication.shared.endBackgroundTask(task) }
            do {
                guard let token = try await GoogleAuth.shared.accessToken() else { return }
                let drive = Drive(token: token)
                let existing = try await drive.list(prefix: name).first { $0.name == name }
                let file = try await drive.upload(name: name, existing: existing?.id, bytes: bytes)
                remember(file)
                SyncKeys.uploaded = fingerprint
            } catch {
                // The next round uploads it.
            }
        }
    }

    private func ownName() throws -> String {
        guard let vault = KeycoveCore.vaultId() else { throw RoundFailure(message: "Keycove is locked") }
        return "kc-\(vault)-\(try KeycoveCore.deviceId())\(Self.snapshotSuffix)"
    }

    // MARK: Connecting

    /// Shows Google's sign-in sheet and returns an access token. Throws `CancellationError` when the person backs out (nothing
    /// to show), or an error with a message to show.
    func signIn() async throws -> String {
        try await GoogleAuth.shared.signIn()
    }

    /// After the person allowed access: remembers the account and syncs at once. Returns an error message, or nil.
    func connected(token: String) async -> String? {
        do {
            let email = try await Drive(token: token).email()
            SyncKeys.connected = true
            SyncKeys.email = email
            SyncKeys.forgetProgress()
            checked = false
            status = Status(connected: true, email: email)
            now()
            return nil
        } catch {
            return describe(error)
        }
    }

    /// Stops syncing and forgets the account.
    func disconnect() {
        scheduled?.cancel()
        checked = false
        SyncKeys.forgetProgress()
        SyncKeys.connected = false
        SyncKeys.email = ""
        SyncKeys.lastSync = 0
        status = Status()
        // Withdraws the access at Google and drops the refresh token (read when this task starts).
        Task { await GoogleAuth.shared.revokeAndForget() }
    }

    /// Every vault in the account, the most recently synced first. An account can hold more than one (a vault made again
    /// after a reset): setting up tries each with the credentials given, so the one they open is taken.
    func findVaults(token: String) async throws -> [Found] {
        let drive = Drive(token: token)
        let files = try await drive.list(prefix: "kc-").filter { $0.name.hasSuffix(Self.snapshotSuffix) }
        var groups: [String: [DriveFile]] = [:]
        for file in files {
            if let vault = vaultOf(file.name) { groups[vault, default: []].append(file) }
        }
        let newest = groups.values
            .compactMap { copies in copies.max { $0.modified < $1.modified }.map { ($0, copies.count) } }
            .sorted { $0.0.modified > $1.0.modified }
        var found: [Found] = []
        for (file, devices) in newest {
            found.append(Found(snapshot: try await drive.download(file.id), devices: devices, modified: file.modified))
        }
        return found
    }

    /// After joining a vault found on Drive: keep syncing with it.
    func joined(token: String) {
        Task { _ = await connected(token: token) }
    }

    // MARK: A round trip

    private func remember(_ file: DriveFile) {
        var seen = SyncKeys.seen
        seen[file.id] = file.modified
        SyncKeys.seen = seen
    }

    private func round(retryToken: String?) async throws {
        let token: String
        if let retryToken {
            token = retryToken
        } else if let fresh = try await GoogleAuth.shared.accessToken() {
            token = fresh
        } else {
            throw NeedsSignIn()
        }
        do {
            try await roundWith(Drive(token: token))
        } catch let failed as DriveError where failed.status == 401 && retryToken == nil {
            // An access token can die early: ask for a new one.
            guard let renewed = try await GoogleAuth.shared.renewed(refused: token) else { throw NeedsSignIn() }
            try await round(retryToken: renewed)
        }
    }

    private func roundWith(_ drive: Drive) async throws {
        guard let vault = KeycoveCore.vaultId() else { return }
        let own = try ownName()
        // The whole account, so another vault synced into it shows up.
        let everything = try await drive.list(prefix: "kc-")
        let others = otherVaults(everything, vault: vault)
        if !others.isEmpty {
            status.conflict = others
            return
        }
        checked = true
        let files = everything.filter { $0.name.hasPrefix("kc-\(vault)-") }
        var seen = SyncKeys.seen

        // Theirs first, so ours carries the merge.
        var changed = false
        var failure: String?
        for file in files {
            if !file.name.hasSuffix(Self.snapshotSuffix) || file.name == own || seen[file.id] == file.modified { continue }
            do {
                let bytes = try await drive.download(file.id)
                let report = try await Session.shared.work { try KeycoveCore.mergeBackup(backup: bytes) }
                if report.added + report.updated + report.removed > 0 || report.passwordChanged { changed = true }
                seen[file.id] = file.modified
            } catch let failed as DriveError where failed.status == 401 {
                throw failed
            } catch {
                failure = describe(error)
            }
        }
        SyncKeys.seen = seen
        if changed { Session.shared.reload(quiet: true) }

        let fingerprint = try await Session.shared.work { try KeycoveCore.syncFingerprint() }.base64EncodedString()
        let existing = files.first { $0.name == own }
        if existing == nil || fingerprint != SyncKeys.uploaded {
            let bytes = try await Session.shared.work { try KeycoveCore.exportBackup() }
            let file = try await drive.upload(name: own, existing: existing?.id, bytes: bytes)
            remember(file)
            SyncKeys.uploaded = fingerprint
        }

        if Look.shared.sync { try await syncLook(drive, vault: vault, files: files) }
        if let failure { throw RoundFailure(message: failure) }
    }

    /// The vault id in a snapshot's name: `kc-<32 hex>-<device>.kcsnap`.
    private func vaultOf(_ name: String) -> String? {
        guard name.hasPrefix("kc-"), name.hasSuffix(Self.snapshotSuffix) else { return nil }
        let id = String(name.dropFirst(3).prefix { $0 != "-" })
        let hex = Set("0123456789abcdef")
        return id.count == 32 && id.allSatisfy({ hex.contains($0) }) ? id : nil
    }

    private func otherVaults(_ files: [DriveFile], vault: String) -> [OtherVault] {
        var groups: [String: [DriveFile]] = [:]
        for file in files {
            if let id = vaultOf(file.name), id != vault { groups[id, default: []].append(file) }
        }
        return groups
            .map { id, copies in OtherVault(id: id, devices: copies.count, modified: copies.map(\.modified).max() ?? "") }
            .sorted { $0.modified > $1.modified }
    }

    // MARK: Another vault in the account

    /// Keeps this vault: the other vaults' files leave Drive, then sync goes on. Returns an error message, or nil.
    func keepThisVault() async -> String? {
        let others = status.conflict.map(\.id)
        do {
            guard let token = try await GoogleAuth.shared.accessToken() else { throw NeedsSignIn() }
            let drive = Drive(token: token)
            for other in others { try await removeVault(drive, vault: other) }
        } catch is NeedsSignIn {
            return L("drive_needs_sign_in")
        } catch {
            return describe(error)
        }
        status.conflict = []
        now()
        return nil
    }

    /// Takes the newest other vault in this one's place: opens it with its master password and Secret Key first, then removes
    /// this vault's files from Drive and swaps the vaults. Returns an error message, or nil once the other vault is open here.
    func useOtherVault(password: Data, secretKey: String) async -> String? {
        guard let other = status.conflict.first?.id, let own = KeycoveCore.vaultId() else { return L("conflict_gone") }
        do {
            guard let token = try await GoogleAuth.shared.accessToken() else { throw NeedsSignIn() }
            let drive = Drive(token: token)
            let copies = try await drive.list(prefix: "kc-\(other)-").filter { $0.name.hasSuffix(Self.snapshotSuffix) }
            guard let newest = copies.max(by: { $0.modified < $1.modified }) else {
                throw RoundFailure(message: L("conflict_gone"))
            }
            let snapshot = try await drive.download(newest.id)
            try await Session.shared.work {
                try KeycoveCore.stageVaultReplacement(snapshot: snapshot, password: password, secretKey: secretKey)
            }
            do {
                try await removeVault(drive, vault: own)
            } catch {
                KeycoveCore.cancelVaultReplacement()
                throw error
            }
        } catch is NeedsSignIn {
            return L("drive_needs_sign_in")
        } catch {
            return describe(error)
        }
        do {
            try KeycoveCore.finishVaultReplacement()
        } catch {
            return describe(error)
        }
        // The other vault's Secret Key opens it from now on; the biometric key was for this one.
        Keys.saveSecretKey(secretKey)
        Keys.clearBiometric()
        SyncKeys.forgetProgress()
        checked = false
        status.conflict = []
        Session.shared.refresh()
        return nil
    }

    private func removeVault(_ drive: Drive, vault: String) async throws {
        for file in try await drive.list(prefix: "kc-\(vault)-") { try await drive.delete(file.id) }
    }

    // MARK: The look

    private func syncLook(_ drive: Drive, vault: String, files: [DriveFile]) async throws {
        let lookName = "kc-\(vault)-look.kclook"
        let pictureName = "kc-\(vault)-picture.kcpic"
        let lookFile = files.first { $0.name == lookName }
        let pictureFile = files.first { $0.name == pictureName }
        let look = Look.shared

        if let lookFile, lookFile.modified != SyncKeys.lookSeen {
            let plain = try KeycoveCore.openShared(label: Self.lookLabel, sealed: try await drive.download(lookFile.id))
            if let remote = Look.parse(plain) {
                SyncKeys.lookSeen = lookFile.modified
                SyncKeys.lookRemoteChangedAt = remote.changedAt
                SyncKeys.lookRemoteSha = remote.pictureSha
                SyncKeys.lookRemote = String(data: Look.toRemoteJson(remote), encoding: .utf8)
            }
        }
        let remoteChangedAt = lookFile == nil ? -1 : SyncKeys.lookRemoteChangedAt
        let local = look.choice

        if lookFile != nil, remoteChangedAt > local.changedAt {
            guard let text = SyncKeys.lookRemote, let remote = Look.parse(Data(text.utf8)) else { return }
            if !look.hasPicture(remote) {
                guard case .custom(let name) = Look.wallpaper(of: remote.wallpaper), let pictureFile else { return }
                let bytes = try KeycoveCore.openShared(label: Self.pictureLabel, sealed: try await drive.download(pictureFile.id))
                if let sha = remote.pictureSha, Look.sha256(bytes) != sha { return }
                guard look.savePicture(name: name, bytes: bytes) else { return }
            }
            look.adopt(remote)
            return
        }

        if lookFile == nil || local.changedAt > remoteChangedAt {
            let sha = look.pictureSha()
            if let sha, sha != SyncKeys.lookRemoteSha,
               case .custom(let name) = look.wallpaper, let file = look.pictureFile(name), let bytes = try? Data(contentsOf: file) {
                let sealed = try KeycoveCore.sealShared(label: Self.pictureLabel, plain: bytes)
                _ = try await drive.upload(name: pictureName, existing: pictureFile?.id, bytes: sealed)
            }
            let sealed = try KeycoveCore.sealShared(label: Self.lookLabel, plain: look.toJson())
            let uploaded = try await drive.upload(name: lookName, existing: lookFile?.id, bytes: sealed)
            SyncKeys.lookSeen = uploaded.modified
            SyncKeys.lookRemoteChangedAt = local.changedAt
            SyncKeys.lookRemoteSha = sha
        }
    }
}
