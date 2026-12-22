// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation
import KeycoveCore

/// The problem log behind Settings > About > Report a problem, one file for the app and its
/// extensions. Errors are written as domain and number: a text can hold a site or an account.
enum Problems {
    /// Started once per process, before the vault.
    static let start: Void = {
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "?"
        // The vault folder is left out of backups.
        KeycoveCore.startProblemLog(path: Shared.vaultDirectory.appendingPathComponent("problems.log").path, version: version)
    }()

    static func note(_ area: String, _ event: String, _ error: Error) {
        // The core notes its own errors, with their place.
        if error is KeycoveError || error is SyncError || error is CancellationError { return }
        let error = error as NSError
        note(area, event, code: "\(error.domain):\(error.code)")
    }

    static func note(_ area: String, _ event: String, code: String) {
        _ = start
        KeycoveCore.noteProblem(area: area, event: event, code: code)
    }
}
