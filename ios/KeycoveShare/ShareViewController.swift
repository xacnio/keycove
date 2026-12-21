// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import UIKit
import UniformTypeIdentifiers
import KeycoveCore

/// "Add to Keycove": saves the shared page or text as a login, on every supported iOS.
/// Runs its own copy of the Rust vault: starts locked, asks to unlock, locks again on dismiss.
final class ShareViewController: UIViewController {
    private var model: ShareModel?

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = UIColor(red: 0.051, green: 0.051, blue: 0.078, alpha: 1)
        Shared.startVault()

        let model = ShareModel(
            done: { [weak self] in self?.finish() },
            cancel: { [weak self] in self?.abandon() }
        )
        self.model = model

        let host = UIHostingController(rootView: ShareRoot(model: model))
        addChild(host)
        host.view.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(host.view)
        NSLayoutConstraint.activate([
            host.view.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            host.view.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            host.view.topAnchor.constraint(equalTo: view.topAnchor),
            host.view.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
        host.didMove(toParent: self)

        let items = extensionContext?.inputItems ?? []
        Task { @MainActor in
            let content = await Self.read(items)
            model.prefill(content)
            await model.start()
        }
    }

    /// Also on system dismissal: lock whatever was open.
    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        KeycoveCore.lock()
    }

    private func finish() {
        KeycoveCore.lock()
        extensionContext?.completeRequest(returningItems: nil)
    }

    private func abandon() {
        KeycoveCore.lock()
        extensionContext?.cancelRequest(withError: NSError(domain: NSCocoaErrorDomain, code: NSUserCancelledError))
    }

    // MARK: Reading what was shared

    /// Safari gives the page address as a URL; the title is in attributedTitle or attributedContentText.
    private static func read(_ inputItems: [Any]) async -> SharedContent {
        var urls: [String] = []
        var texts: [String] = []
        var pageTitle: String?
        for case let item as NSExtensionItem in inputItems {
            if pageTitle == nil {
                let candidate = item.attributedTitle?.string ?? item.attributedContentText?.string
                if let candidate, !candidate.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { pageTitle = candidate }
            }
            for provider in item.attachments ?? [] {
                if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier) {
                    if let value = try? await provider.loadItem(forTypeIdentifier: UTType.url.identifier, options: nil) {
                        if let url = value as? URL {
                            if !url.isFileURL { urls.append(url.absoluteString) }
                        } else if let text = value as? String {
                            urls.append(text)
                        }
                    }
                } else if provider.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) {
                    if let value = try? await provider.loadItem(forTypeIdentifier: UTType.plainText.identifier, options: nil) {
                        if let text = value as? String {
                            texts.append(text)
                        } else if let url = value as? URL, !url.isFileURL {
                            urls.append(url.absoluteString)
                        }
                    }
                }
            }
        }
        return SharedParsing.content(urlStrings: urls, texts: texts, pageTitle: pageTitle)
    }
}
