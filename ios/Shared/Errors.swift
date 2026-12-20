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

/// The words to show for any error: the vault's own, the sync's (the core's text, the same on every app; empty for a
/// sign-in the person cancelled), or the system's.
func describe(_ error: Error) -> String {
    if let error = error as? KeycoveError { return error.text }
    if let error = error as? SyncError { return KeycoveCore.syncErrorText(error: error) }
    return error.localizedDescription
}
