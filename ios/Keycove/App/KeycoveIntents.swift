import AppIntents
import KeycoveCore

// Siri and the Shortcuts app (iOS 16+): lock the vault, make a password without opening the app, or open the app on
// the generator, a new login or search. Nothing here reads the vault: a shortcut never hands a saved password out.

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

    // Literals, as the attribute needs them: the generator's bounds and default (`generatorLimits`).
    @Parameter(title: "intent_length", default: 20, inclusiveRange: (4, 128))
    var length: Int

    @Parameter(title: "intent_symbols", default: true)
    var symbols: Bool

    func perform() async throws -> some IntentResult & ReturnsValue<String> & ProvidesDialog {
        let password = try KeycoveCore.generatePassword(length: UInt32(length), digits: true, symbols: symbols)
        return .result(value: password, dialog: IntentDialog(stringLiteral: password))
    }
}

/// Opens the app on the generator.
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

/// Opens the app on a new login (after unlocking, when locked).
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

/// Opens the app with its search field up.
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
