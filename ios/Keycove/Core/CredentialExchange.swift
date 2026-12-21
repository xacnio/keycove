import SwiftUI
import Combine
import AuthenticationServices
import KeycoveCore

/// Credential Exchange (iOS 26): Apple's Passwords app, or another password manager, hands its logins straight to Keycove
/// ("Export to an App"), with no file in between. The system opens the app with a user activity holding a one-use token
/// (the AutoFill extension's `SupportsCredentialExchange` capability is what makes Keycove a destination). Once the vault is
/// open (the lock screen first, when it is locked), `ASCredentialImportManager` turns the token into the other app's
/// accounts. They go to the library as CXF JSON, which Apple's types encode to field for field, and the library maps them
/// (`keycove_core::import::credential_exchange`), so every app imports them the same way. Then the same preview as a file
/// import (Settings › Import) shows what came; nothing is added before the person confirms.
@MainActor
final class CredentialExchange: ObservableObject {
    static let shared = CredentialExchange()

    /// A token the system gave, waiting for the vault to open.
    @Published private(set) var waiting: UUID?
    /// What the other app sent, for the preview sheet.
    @Published var shown: ExchangeShown?
    /// Tokens already taken: the same activity can arrive both with the launch and through SwiftUI.
    private var taken: Set<UUID> = []
    private var reading = false

    /// The activity the system opened the app with; any other activity is left alone.
    nonisolated static func take(_ activity: NSUserActivity) {
        guard #available(iOS 26.0, *),
              activity.activityType == ASCredentialExchangeActivity,
              let token = activity.userInfo?[ASCredentialImportToken] as? UUID else { return }
        Task { @MainActor in CredentialExchange.shared.receive(token) }
    }

    private func receive(_ token: UUID) {
        guard !taken.contains(token) else { return }
        taken.insert(token)
        waiting = token
        if Session.shared.state == .locked { Toaster.shared.show(L("ios_exchange_unlock")) }
    }

    /// Reads what the other app sent, now that the vault is open. The token is used once: a failure is told, not retried.
    func readIfReady() {
        guard let token = waiting, !reading, Session.shared.state == .unlocked else { return }
        guard #available(iOS 26.0, *) else { return }
        waiting = nil
        reading = true
        Task { @MainActor in
            defer { self.reading = false }
            do {
                let data = try await ASCredentialImportManager().importCredentials(token: token)
                let accounts = data.accounts
                var preview = try await Session.shared.work { try CredentialExchange.read(accounts) }
                // The preview says where the items come from: the other app by its own name ("Passwords").
                if !data.exporterDisplayName.isEmpty { preview.format = data.exporterDisplayName }
                self.shown = ExchangeShown(preview: preview)
            } catch {
                Toaster.shared.show(L("ios_exchange_failed", describe(error)))
            }
        }
    }

    /// The accounts to the library as CXF JSON. Only counts come back; the JSON is wiped once the library has its copy.
    @available(iOS 26.0, *)
    nonisolated private static func read(_ accounts: [ASImportableAccount]) throws -> ImportPreview {
        let encoder = JSONEncoder()
        // CXF writes times as Unix seconds (Apple's types read them back the same way).
        encoder.dateEncodingStrategy = .secondsSince1970
        var json = try encoder.encode(accounts)
        defer { json.resetBytes(in: json.startIndex..<json.endIndex) }
        return try KeycoveCore.importExchange(json: json)
    }

    /// Adds what the preview showed (as Settings › Import does).
    func commit(skip: Bool) async throws {
        let result = try await Session.shared.work { try KeycoveCore.importCommit(skipDuplicates: skip) }
        Session.shared.reload()
        var text = Lp("import_done", Int(result.added))
        if result.failedFiles > 0 { text += " · " + Lp("import_files_failed", Int(result.failedFiles)) }
        Toaster.shared.show(text)
        shown = nil
    }

    /// The vault locked while the preview was up: what was read is forgotten.
    func close() {
        shown = nil
        KeycoveCore.importCancel()
    }
}

struct ExchangeShown: Identifiable {
    let id = UUID()
    let preview: ImportPreview
}

/// The app's side of Credential Exchange, on the root view: takes the system's activity (iOS 26; nothing on older
/// systems), reads what came once the vault is open, and shows the import preview over whatever screen is up.
struct CredentialExchangeHost: ViewModifier {
    @ObservedObject private var exchange = CredentialExchange.shared
    @ObservedObject private var session = Session.shared

    func body(content: Content) -> some View {
        receiving(content)
            // A token, and the vault open: read it a moment later, once the values have changed (these fire before they
            // do) and the screens have settled after the unlock.
            .onReceive(exchange.$waiting.combineLatest(session.$state)) { token, state in
                guard token != nil, state == .unlocked else { return }
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { exchange.readIfReady() }
            }
            .onChangeCompat(of: session.state) { _, state in
                if state != .unlocked && exchange.shown != nil { exchange.close() }
            }
            // Closed without importing (or after): the library forgets what it read.
            .sheet(item: $exchange.shown, onDismiss: { KeycoveCore.importCancel() }) { shown in
                ImportPreviewSheet(preview: shown.preview) { skip in
                    try await exchange.commit(skip: skip)
                }
            }
    }

    @ViewBuilder
    private func receiving(_ content: Content) -> some View {
        if #available(iOS 26.0, *) {
            content.onContinueUserActivity(ASCredentialExchangeActivity) { activity in CredentialExchange.take(activity) }
        } else {
            content
        }
    }
}

extension View {
    /// Credential Exchange's way in (`CredentialExchangeHost`).
    func credentialExchange() -> some View {
        modifier(CredentialExchangeHost())
    }
}
