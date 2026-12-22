// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation
import CloudKit
import CryptoKit
import KeycoveCore

/// iCloud store: one KCFile record per file in the user's private database (record name = file name).
/// Desktop and Android use the same records via CloudKit Web Services. Methods block: sync thread only.
final class CloudKitStore: RemoteStore, @unchecked Sendable {
    private static let containerId = "iCloud.dev.xacnio.keycove"
    private static let recordType = "KCFile"

    private static var container: CKContainer { CKContainer(identifier: containerId) }
    private var database: CKDatabase { Self.container.privateCloudDatabase }

    /// The account this connection was made with. iOS moves the app to another one silently, and the
    /// vault must not follow. nil until first seen, for connections made before it was kept.
    private var user: String?
    private let seen: (String) -> Void
    private let lock = NSLock()

    init(user: String? = nil, seen: @escaping (String) -> Void = { _ in }) {
        self.user = user
        self.seen = seen
    }

    /// Stable per account; hashed, as only sameness matters.
    static func userHash() async throws -> String {
        do {
            return hash(try await container.userRecordID())
        } catch let failed as CKError {
            throw SyncError(remote(failed))
        }
    }

    private static func hash(_ id: CKRecord.ID) -> String {
        SHA256.hash(data: Data(id.recordName.utf8)).map { String(format: "%02x", $0) }.joined()
    }

    private func checkUser() throws {
        let now = try mapped { Self.hash(try await Self.container.userRecordID()) }
        lock.lock()
        defer { lock.unlock() }
        if let user {
            guard user == now else { throw StoreError.OtherAccount }
        } else {
            user = now
            seen(now)
        }
    }

    /// Throws `SyncError.SignedOut` unless signed in to iCloud with iCloud Drive on for apps.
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
        try checkUser()
        return try mapped { [database] in
            // CloudKit caps BEGINS_WITH values at 30 chars; our prefix `kc-<32 hex vault id>-` is 36.
            // Query the first 30 (still unique to the vault) and filter on the full prefix.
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
            // As the other stores' limit in the shared library.
            let size = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
            guard size <= 256 * 1024 * 1024 else {
                throw StoreError.Api(status: 0, detail: "\(id) is too large")
            }
            return try Data(contentsOf: url)
        }
    }

    /// Overwrites the record; the name is the record, so `existing` is unused.
    func upload(name: String, existing: String?, bytes: Data) throws -> RemoteFile {
        try checkUser()
        // Assets upload from a file: a temp one, removed after save.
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
        try checkUser()
        do {
            _ = try mapped { [database] in try await database.deleteRecord(withID: CKRecord.ID(recordName: id)) }
        } catch StoreError.Api(let status, _) where status == UInt16(CKError.Code.unknownItem.rawValue) {
        }
    }

    func session() -> Data? { nil }

    func takeSessionChanged() -> Bool { false }

    func disconnect() {}

    /// Same format as every provider: `2026-12-18T03:21:56.599Z`.
    private static func stamp(_ date: Date?) -> String {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        formatter.timeZone = TimeZone(identifier: "UTC")
        return formatter.string(from: date ?? Date())
    }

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
    init(_ error: StoreError) {
        switch error {
        case .SignedOut: self = .SignedOut(provider: .iCloud)
        case .Offline(let reason): self = .Offline(provider: .iCloud, reason: reason)
        case .Api(let status, let detail): self = .Api(provider: .iCloud, status: status, detail: detail)
        case .OtherAccount: self = .OtherAccount(provider: .iCloud)
        }
    }
}
