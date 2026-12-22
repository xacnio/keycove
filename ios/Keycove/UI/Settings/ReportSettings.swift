// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import AuthenticationServices
import KeycoveCore
import MessageUI
import SwiftUI
import UIKit

/// The report the user can email. Nothing is sent by itself.
enum ProblemReport {
    static let subject = "Keycove problem report"

    /// Exactly what the email holds.
    @MainActor
    static func text() async -> String {
        let autofill = await withCheckedContinuation { continuation in
            ASCredentialIdentityStore.shared.getState { continuation.resume(returning: $0.isEnabled) }
        }
        // English for the developer. Nothing about the vault or its owner.
        let facts = [
            "Keycove \(AppInfo.version) (\(AppInfo.build)) for iOS",
            "System: \(UIDevice.current.systemName) \(UIDevice.current.systemVersion)",
            "Device: \(model)",
            "Language: \(Locale.preferredLanguages.first ?? "?")",
            "AutoFill: \(autofill ? "on" : "off")",
            "Sync: \(CloudSync.shared.status.provider?.rawValue ?? "off")",
        ]
        return KeycoveCore.problemReport(prompt: L("report_prompt"), facts: facts)
    }

    /// "iPhone17,1". `UIDevice.model` says only "iPhone", and its name can be a person's.
    private static var model: String {
        var system = utsname()
        uname(&system)
        return withUnsafeBytes(of: &system.machine) { bytes in
            String(decoding: bytes.prefix { $0 != 0 }, as: UTF8.self)
        }
    }
}

extension View {
    /// Set `sending` to write the email: in the Mail sheet, or in the mail app the user chose.
    func reportMail(_ sending: Binding<Bool>) -> some View { modifier(ReportMail(sending: sending)) }
}

private struct ReportMail: ViewModifier {
    @Binding var sending: Bool
    @State private var composing = false
    @State private var text = ""
    @Environment(\.openURL) private var openURL

    func body(content: Content) -> some View {
        content
            .onChangeCompat(of: sending) { _, new in
                guard new else { return }
                sending = false
                Task { @MainActor in
                    text = await ProblemReport.text()
                    if MFMailComposeViewController.canSendMail() {
                        composing = true
                        return
                    }
                    let link = KeycoveCore.problemMailLink(to: AppInfo.email, subject: ProblemReport.subject, body: text)
                    guard let url = URL(string: link) else { return }
                    openURL(url) { accepted in
                        if !accepted { Task { @MainActor in Toaster.shared.show(L("report_no_mail")) } }
                    }
                }
            }
            .sheet(isPresented: $composing) {
                MailSheet(text: text) { composing = false }.ignoresSafeArea()
            }
    }
}

private struct MailSheet: UIViewControllerRepresentable {
    let text: String
    let done: () -> Void

    func makeCoordinator() -> Coordinator { Coordinator(done: done) }

    func makeUIViewController(context: Context) -> MFMailComposeViewController {
        let mail = MFMailComposeViewController()
        mail.mailComposeDelegate = context.coordinator
        mail.setToRecipients([AppInfo.email])
        mail.setSubject(ProblemReport.subject)
        mail.setMessageBody(text, isHTML: false)
        return mail
    }

    func updateUIViewController(_ controller: MFMailComposeViewController, context: Context) {}

    final class Coordinator: NSObject, MFMailComposeViewControllerDelegate {
        private let done: () -> Void

        init(done: @escaping () -> Void) { self.done = done }

        func mailComposeController(
            _ controller: MFMailComposeViewController, didFinishWith result: MFMailComposeResult, error: Error?
        ) {
            done()
        }
    }
}

/// Settings > About > Report a problem: the report as it would be sent, and the email.
struct ReportSettingsPage: View {
    @State private var sending = false
    @State private var text = ""
    @State private var problems = false

    var body: some View {
        PrefPage(title: L("report_title")) {
            PrefIntro(L("report_intro"))
            PrefGroup {
                PrefRow(title: L("report_send"), subtitle: AppInfo.email, symbol: "envelope", tint: PrefHue.app, action: { sending = true }) {
                    PrefChevron()
                }
                PrefDivider()
                PrefRow(title: L("report_copy"), symbol: "doc.on.doc", tint: PrefHue.app, action: {
                    UIPasteboard.general.string = text
                    Toaster.shared.show(L("report_copied"))
                })
                if problems {
                    PrefDivider()
                    PrefRow(title: L("report_clear"), symbol: "trash", tint: PrefHue.app, action: {
                        KeycoveCore.clearProblemLog()
                        Toaster.shared.show(L("report_cleared"))
                        Task { await load() }
                    })
                }
            }
            PrefGroup(L("report_contents")) {
                Text(text)
                    .font(.geistMono(12))
                    .foregroundStyle(Palette.dim)
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(16)
            }
        }
        .task { await load() }
        .reportMail($sending)
    }

    @MainActor
    private func load() async {
        text = await ProblemReport.text()
        problems = KeycoveCore.problemCount() > 0
    }
}
