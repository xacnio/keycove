import Foundation
import KeycoveCore

extension KeycoveError {
    /// The message, already in words for the person (translated by the Rust side).
    var text: String {
        switch self {
        case .WrongCredentials(let message), .Locked(let message), .Failed(let message):
            return message
        }
    }

    var isWrongCredentials: Bool {
        if case .WrongCredentials = self { return true }
        return false
    }
}

extension SyncProvider {
    /// The name the person reads.
    var name: String { L(self == .google ? "cloud_provider_google" : "cloud_provider_icloud") }
}

extension SyncError {
    /// What the sync engine reports, in the app's words. Empty for a sign-in the person cancelled (nothing to show).
    var text: String {
        switch self {
        case .NotConfigured(.google): return L("drive_not_configured")
        case .NotConfigured(.iCloud): return L("ios_icloud_not_configured")
        // Google is allowed again from the settings; iCloud comes back once the device is signed in.
        case .SignedOut(.google): return L("drive_needs_sign_in")
        case .SignedOut(.iCloud): return L("icloud_no_account")
        case .Offline(let provider, _): return L("ios_sync_offline", provider.name)
        case .Api(let provider, let status, let message): return L("ios_sync_api", provider.name, String(status), message)
        case .Locked: return L("ios_sync_locked")
        case .WrongCredentials: return L("ios_sync_wrong_credentials")
        case .Gone: return L("conflict_gone")
        case .Inconsistent(let provider): return L("ios_sync_inconsistent", provider.name)
        case .NotConnected: return L("ios_sync_not_connected")
        case .Cancelled: return ""
        case .TimedOut: return L("icloud_sign_in_timeout")
        case .Failed(let message): return message
        }
    }
}

/// The words to show for any error: the vault's own, the sync's, or the system's.
func describe(_ error: Error) -> String {
    if let error = error as? KeycoveError { return error.text }
    if let error = error as? SyncError { return error.text }
    return error.localizedDescription
}
