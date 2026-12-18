import Foundation
import CloudKit
import KeycoveCore

/// iCloud as a sync provider: Keycove's container in the person's private database (docs/sync.md, "iCloud"), through the
/// device's iCloud account, so there is no sign-in screen and no session to keep. One `KCFile` record per file: its record
/// name and its `name` field are the file name, its `data` asset the bytes. The desktop and Android reach the same records
/// over CloudKit Web Services.
///
/// The shared sync engine calls it and waits: every method blocks on CloudKit's async calls, so it runs only on the sync
/// thread (`CloudSync`), never on the main thread.
final class CloudKitStore: RemoteStore, @unchecked Sendable {
    private static let containerId = "iCloud.dev.xacnio.keycove"
    private static let recordType = "KCFile"

    private static var container: CKContainer { CKContainer(identifier: containerId) }
    private var database: CKDatabase { Self.container.privateCloudDatabase }

    /// Throws `SyncError.SignedOut` unless the device is signed in to iCloud (with iCloud Drive on for apps).
    static func checkAccount() async throws {
        let status: CKAccountStatus
        do {
            status = try await container.accountStatus()
        } catch let failed as CKError {
            throw SyncError(remote(failed))
        }
        guard status == .available else { throw SyncError.SignedOut(provider: .iCloud) }
    }

    func provider() -> SyncProvider { .iCloud }

    /// iCloud doesn't say which account it is.
    func account() -> String { "" }

    func list(prefix: String) throws -> [RemoteFile] {
        try mapped { [database] in
            // CloudKit caps a BEGINS_WITH filter value at 30 characters, but our prefix is
            // `kc-<32 hex vault id>-` (36). Query with the first 30 (still unique to this vault)
            // and keep only the records whose name matches the full prefix.
            let queryPrefix = String(prefix.prefix(30))
            let query = CKQuery(recordType: Self.recordType, predicate: NSPredicate(format: "name BEGINSWITH %@", queryPrefix))
            var files: [RemoteFile] = []
            var page = try await database.records(matching: query, desiredKeys: ["name"])
            while true {
                for (_, result) in page.matchResults {
                    let record = try result.get()
                    let name = record["name"] as? String ?? record.recordID.recordName
                    guard name.hasPrefix(prefix) else { continue }
                    files.append(RemoteFile(
                        id: record.recordID.recordName,
                        name: name,
                        modified: Self.stamp(record.modificationDate),
                        size: 0
                    ))
                }
                guard let cursor = page.queryCursor else { break }
                page = try await database.records(continuingMatchFrom: cursor, desiredKeys: ["name"])
            }
            return files
        }
    }

    func download(id: String) throws -> Data {
        try mapped { [database] in
            let record = try await database.record(for: CKRecord.ID(recordName: id))
            guard let asset = record["data"] as? CKAsset, let url = asset.fileURL else {
                throw StoreError.Api(status: 0, detail: "\(id) has no data")
            }
            return try Data(contentsOf: url)
        }
    }

    /// Writes the record whole, whatever the server has (the name is the record, so `existing` is not needed).
    func upload(name: String, existing: String?, bytes: Data) throws -> RemoteFile {
        // An asset is uploaded from a file: a temporary one, gone once the record is saved.
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        do {
            try bytes.write(to: file, options: .completeFileProtectionUntilFirstUserAuthentication)
        } catch {
            throw StoreError.Api(status: 0, detail: error.localizedDescription)
        }
        defer { try? FileManager.default.removeItem(at: file) }
        return try mapped { [database] in
            let record = CKRecord(recordType: Self.recordType, recordID: CKRecord.ID(recordName: name))
            record["name"] = name as NSString
            record["data"] = CKAsset(fileURL: file)
            let saved = try await database.modifyRecords(saving: [record], deleting: [], savePolicy: .allKeys)
            guard let result = saved.saveResults[record.recordID] else {
                throw StoreError.Api(status: 0, detail: "\(name) was not saved")
            }
            let stored = try result.get()
            return RemoteFile(id: name, name: name, modified: Self.stamp(stored.modificationDate), size: UInt64(bytes.count))
        }
    }

    func delete(id: String) throws {
        do {
            _ = try mapped { [database] in try await database.deleteRecord(withID: CKRecord.ID(recordName: id)) }
        } catch StoreError.Api(let status, _) where status == UInt16(CKError.Code.unknownItem.rawValue) {
            // Already gone is what was asked.
        }
    }

    /// The device keeps the iCloud sign-in.
    func session() -> Data? { nil }

    func takeSessionChanged() -> Bool { false }

    /// Nothing to withdraw: the app's access is the device's iCloud account.
    func disconnect() {}

    /// A record's modification time the way every provider writes it: `2026-12-18T03:21:56.599Z`.
    private static func stamp(_ date: Date?) -> String {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        formatter.timeZone = TimeZone(identifier: "UTC")
        return formatter.string(from: date ?? Date())
    }

    /// Runs CloudKit's async `work` and waits for it, with its errors as the engine's.
    private func mapped<T>(_ work: @escaping () async throws -> T) throws -> T {
        do {
            return try blocking(work)
        } catch let failed as StoreError {
            throw failed
        } catch let failed as CKError {
            throw Self.remote(failed)
        } catch {
            throw StoreError.Api(status: 0, detail: error.localizedDescription)
        }
    }

    private static func remote(_ error: CKError) -> StoreError {
        switch error.code {
        case .partialFailure:
            if let inner = error.partialErrorsByItemID?.values.first as? CKError { return remote(inner) }
        case .notAuthenticated:
            return .SignedOut
        case .networkUnavailable, .networkFailure, .serviceUnavailable, .requestRateLimited, .zoneBusy:
            return .Offline(reason: error.localizedDescription)
        default:
            break
        }
        return .Api(status: UInt16(clamping: error.errorCode), detail: error.localizedDescription)
    }
}

private extension SyncError {
    /// A store's error before connecting, as iCloud's.
    init(_ error: StoreError) {
        switch error {
        case .SignedOut: self = .SignedOut(provider: .iCloud)
        case .Offline(let reason): self = .Offline(provider: .iCloud, reason: reason)
        case .Api(let status, let detail): self = .Api(provider: .iCloud, status: status, detail: detail)
        }
    }
}
