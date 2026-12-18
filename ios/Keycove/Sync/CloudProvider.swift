import Foundation
import KeycoveCore

/// Where a vault syncs (docs/sync.md). The id is what the settings store and what every platform calls it.
enum CloudProvider: String, CaseIterable {
    case google
    case icloud

    init(_ provider: SyncProvider) {
        self = provider == .google ? .google : .icloud
    }

    /// The name the person reads.
    var name: String { L(self == .google ? "cloud_provider_google" : "cloud_provider_icloud") }

    /// As the shared sync engine calls it.
    var sync: SyncProvider { self == .google ? .google : .iCloud }

    /// The provider's store, for the sync engine; blocks (call it on the sync thread). Google is asked for the account's
    /// address over the network when `email` is nil. iCloud uses the device's account.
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

/// Runs async work to the end from a thread that may block (the sync thread, never the main thread nor Swift
/// concurrency's pool): the work itself runs on the pool, so waiting here can't starve it.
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
