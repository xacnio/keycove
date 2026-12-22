// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation
import KeycoveCore

extension KeycoveError {
    /// Already localized by the Rust side.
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

/// Vault, sync (core text; empty for a cancelled sign-in) or system message.
func describe(_ error: Error) -> String {
    if let error = error as? KeycoveError { return error.text }
    if let error = error as? SyncError { return KeycoveCore.syncErrorText(error: error) }
    Problems.note("app", "failed", error)
    return error.localizedDescription
}
