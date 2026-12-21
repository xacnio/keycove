// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import Combine
import AuthenticationServices
import KeycoveCore

/// Credential Exchange (iOS 26): the one-use token is redeemed once the vault is open, accounts go
/// to the core as CXF JSON and the usual import preview shows. Nothing is added unconfirmed.
@MainActor
final class CredentialExchange: ObservableObject {
    static let shared = CredentialExchange()

    @Published private(set) var waiting: UUID?
    @Published var shown: ExchangeShown?
    /// The same activity can arrive at launch and through SwiftUI.
    private var taken: Set<UUID> = []
    private var reading = false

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

    /// The token is single-use: a failure is reported, not retried.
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
                if !data.exporterDisplayName.isEmpty { preview.format = data.exporterDisplayName }
                self.shown = ExchangeShown(preview: preview)
            } catch {
                Toaster.shared.show(L("ios_exchange_failed", describe(error)))
            }
        }
    }

    /// Only counts come back; the JSON is wiped once the core has its copy.
    @available(iOS 26.0, *)
    nonisolated private static func read(_ accounts: [ASImportableAccount]) throws -> ImportPreview {
        let encoder = JSONEncoder()
        // CXF uses Unix seconds.
        encoder.dateEncodingStrategy = .secondsSince1970
        var json = try encoder.encode(accounts)
        defer { json.resetBytes(in: json.startIndex..<json.endIndex) }
        return try KeycoveCore.importExchange(json: json)
    }

    func commit(skip: Bool) async throws {
        let result = try await Session.shared.work { try KeycoveCore.importCommit(skipDuplicates: skip) }
        Session.shared.reload()
        var text = Lp("import_done", Int(result.added))
        if result.failedFiles > 0 { text += " · " + Lp("import_files_failed", Int(result.failedFiles)) }
        Toaster.shared.show(text)
        shown = nil
    }

    func close() {
        shown = nil
        KeycoveCore.importCancel()
    }
}

struct ExchangeShown: Identifiable {
    let id = UUID()
    let preview: ImportPreview
}

struct CredentialExchangeHost: ViewModifier {
    @ObservedObject private var exchange = CredentialExchange.shared
    @ObservedObject private var session = Session.shared

    func body(content: Content) -> some View {
        receiving(content)
            // Delayed: these fire before the values change, and screens settle after unlock.
            .onReceive(exchange.$waiting.combineLatest(session.$state)) { token, state in
                guard token != nil, state == .unlocked else { return }
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { exchange.readIfReady() }
            }
            .onChangeCompat(of: session.state) { _, state in
                if state != .unlocked && exchange.shown != nil { exchange.close() }
            }
            // The core drops what it read on dismiss.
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
    func credentialExchange() -> some View {
        modifier(CredentialExchangeHost())
    }
}
