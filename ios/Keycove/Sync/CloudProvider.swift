// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation
import KeycoveCore

/// The raw value is the id stored in settings and shared across platforms.
enum CloudProvider: String, CaseIterable {
    case google
    case icloud

    init(_ provider: SyncProvider) {
        self = provider == .google ? .google : .icloud
    }

    var name: String { L(self == .google ? "cloud_provider_google" : "cloud_provider_icloud") }

    var sync: SyncProvider { self == .google ? .google : .iCloud }

    /// Blocks: call on the sync thread. Google fetches the account address when `email` is nil.
    func store(email: String?) throws -> RemoteStore {
        switch self {
        case .google: return try googleDriveStore(tokens: GoogleTokenSource(), email: email)
        case .icloud: return CloudKitStore()
        }
    }
}

/// "2024-05-01T10:20:30.123Z" as milliseconds since 1970, or nil.
func remoteTime(_ iso: String) -> Int64? {
    let fractional = ISO8601DateFormatter()
    fractional.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    let plain = ISO8601DateFormatter()
    plain.formatOptions = [.withInternetDateTime]
    guard let date = fractional.date(from: iso) ?? plain.date(from: iso) else { return nil }
    return Int64(date.timeIntervalSince1970 * 1000)
}

/// Runs async work to completion from a blocking thread (the sync thread, never main or the pool).
/// The work runs on the pool, so waiting here can't starve it.
func blocking<T>(_ work: @escaping () async throws -> T) throws -> T {
    let box = BlockingResult<T>()
    let done = DispatchSemaphore(value: 0)
    Task.detached {
        do {
            box.result = .success(try await work())
        } catch {
            box.result = .failure(error)
        }
        done.signal()
    }
    done.wait()
    return try box.result!.get()
}

private final class BlockingResult<T>: @unchecked Sendable {
    var result: Result<T, Error>?
}
