import SwiftUI
import UIKit
import UniformTypeIdentifiers
import KeycoveCore

/// "Add to Keycove" in the share sheet: saves the page (or text) being shared as a login. It works on every iOS version the
/// app supports, next to the system's own save prompt of the AutoFill extension (iOS 26.2 and later).
///
/// The vault is in this process's own copy of the Rust library: it starts locked, so saving asks for Face ID / Touch ID (or the
/// master password) first, and the vault is locked again when the sheet goes away.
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

    /// The sheet went away (also when the system dismissed it): lock whatever was open.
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

    /// The shared items as one `SharedContent`: links (Safari gives the page's address as a URL), text, and the page title
    /// (in the item's `attributedTitle`, or its `attributedContentText`).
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
