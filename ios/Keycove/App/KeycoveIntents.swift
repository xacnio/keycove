// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import AppIntents
import KeycoveCore

// Siri and Shortcuts intents (iOS 16+). None reads the vault: no shortcut hands out a password.

@available(iOS 16.0, *)
struct LockVaultIntent: AppIntent {
    static var title: LocalizedStringResource = "intent_lock_title"
    static var description = IntentDescription("intent_lock_text")

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog {
        if Session.shared.state == .unlocked { Session.shared.lockNow() }
        return .result(dialog: IntentDialog(stringLiteral: L("intent_locked")))
    }
}

@available(iOS 16.0, *)
struct GeneratePasswordIntent: AppIntent {
    static var title: LocalizedStringResource = "intent_generate_title"
    static var description = IntentDescription("intent_generate_text")

    // Must be literals in the attribute; keep in sync with generatorLimits.
    @Parameter(title: "intent_length", default: 20, inclusiveRange: (4, 128))
    var length: Int

    @Parameter(title: "intent_symbols", default: true)
    var symbols: Bool

    func perform() async throws -> some IntentResult & ReturnsValue<String> & ProvidesDialog {
        let password = try KeycoveCore.generatePassword(length: UInt32(length), digits: true, symbols: symbols)
        return .result(value: password, dialog: IntentDialog(stringLiteral: password))
    }
}

@available(iOS 16.0, *)
struct OpenGeneratorIntent: AppIntent {
    static var title: LocalizedStringResource = "intent_open_generator_title"
    static var openAppWhenRun = true

    @MainActor
    func perform() async throws -> some IntentResult {
        QuickActions.shared.handle("generator")
        return .result()
    }
}

@available(iOS 16.0, *)
struct NewLoginIntent: AppIntent {
    static var title: LocalizedStringResource = "intent_new_login_title"
    static var openAppWhenRun = true

    @MainActor
    func perform() async throws -> some IntentResult {
        QuickActions.shared.handle("new")
        return .result()
    }
}

@available(iOS 16.0, *)
struct SearchVaultIntent: AppIntent {
    static var title: LocalizedStringResource = "intent_search_title"
    static var openAppWhenRun = true

    @MainActor
    func perform() async throws -> some IntentResult {
        QuickActions.shared.handle("search")
        return .result()
    }
}

@available(iOS 16.0, *)
struct KeycoveShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(intent: LockVaultIntent(), phrases: ["Lock \(.applicationName)"])
        AppShortcut(intent: GeneratePasswordIntent(), phrases: ["Generate a password with \(.applicationName)"])
        AppShortcut(intent: NewLoginIntent(), phrases: ["New login in \(.applicationName)"])
        AppShortcut(intent: SearchVaultIntent(), phrases: ["Search \(.applicationName)"])
    }
}
