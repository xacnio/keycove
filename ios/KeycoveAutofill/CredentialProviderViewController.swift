import AuthenticationServices
import SwiftUI
import UIKit
import KeycoveCore

/// Keycove as an AutoFill provider ("Settings → Passwords → AutoFill Passwords → Keycove"). The system opens this when the
/// person taps a sign-in field and picks Keycove, or one of its suggestions above the keyboard.
///
/// The vault is in this process's own copy of the Rust library: it starts locked, so every fill asks for Face ID / Touch ID
/// (or the master password) first. The Secret Key and the biometric key come from the Keychain group the app shares.
final class CredentialProviderViewController: ASCredentialProviderViewController {
    private var hosting: UIHostingController<AnyView>?

    /// The sheet went away (also when the system's own Cancel dismissed it): lock whatever was open.
    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        KeycoveCore.lock()
    }

    // MARK: The person picks a login

    override func prepareCredentialList(for serviceIdentifiers: [ASCredentialServiceIdentifier]) {
        Shared.startVault()
        show(AutofillTarget.list(domains: Self.hosts(of: serviceIdentifiers)))
    }

    // MARK: The system asks for one login

    override func provideCredentialWithoutUserInteraction(for credentialRequest: ASCredentialRequest) {
        guard let identity = credentialRequest.credentialIdentity as? ASPasswordCredentialIdentity else {
            fail(.failed)
            return
        }
        fillWithoutAsking(identity.recordIdentifier)
    }

    override func prepareInterfaceToProvideCredential(for credentialRequest: ASCredentialRequest) {
        guard let identity = credentialRequest.credentialIdentity as? ASPasswordCredentialIdentity,
              let record = identity.recordIdentifier else {
            fail(.failed)
            return
        }
        Shared.startVault()
        show(AutofillTarget.record(record))
    }

    // iOS 16 and earlier call these; the target is iOS 17, but the older entry points cost nothing.
    override func provideCredentialWithoutUserInteraction(for credentialIdentity: ASPasswordCredentialIdentity) {
        fillWithoutAsking(credentialIdentity.recordIdentifier)
    }

    override func prepareInterfaceToProvideCredential(for credentialIdentity: ASPasswordCredentialIdentity) {
        guard let record = credentialIdentity.recordIdentifier else {
            fail(.failed)
            return
        }
        Shared.startVault()
        show(AutofillTarget.record(record))
    }

    override func prepareInterfaceForExtensionConfiguration() {
        host(AnyView(AutofillConfiguration { [weak self] in self?.extensionContext.completeExtensionConfigurationRequest() }))
    }

#if KEYCOVE_SAVE_PASSWORD_API
    // MARK: Saving a new password (iOS 26.2 and later)
    //
    // The system hands a password the person just made or typed to the chosen AutoFill provider. The two entry points must be
    // declared in the class itself (they override Objective-C methods); the work is in `SavePasswordSupport.swift`. Both names are
    // as Bitwarden's iOS extension uses them: they come from a third-party implementation and are checked against the SDK on
    // the first build with Xcode 26.2 (see ios/README.md, "Save password").

    @available(iOSApplicationExtension 26.2, *)
    override func prepareInterface(for savePasswordRequest: ASSavePasswordRequest) {
        beginSavePassword(Self.draft(from: savePasswordRequest))
    }

    @available(iOSApplicationExtension 26.2, *)
    override func performWithoutUserInteractionIfPossible(savePasswordRequest: ASSavePasswordRequest) {
        saveSilently(Self.draft(from: savePasswordRequest))
    }
#endif

    // MARK: Filling

    /// Only when this process's vault is already open; otherwise the system is told to show the interface.
    private func fillWithoutAsking(_ record: String?) {
        Shared.startVault()
        guard let record, KeycoveCore.isUnlocked() else {
            fail(.userInteractionRequired)
            return
        }
        complete(record)
    }

    private func complete(_ id: String) {
        do {
            let credentials = try KeycoveCore.credentials(id: id, markUsed: true)
            let credential = ASPasswordCredential(user: credentials.username, password: credentials.password)
            extensionContext.completeRequest(withSelectedCredential: credential, completionHandler: nil)
            // The vault never stays open in this process: the next fill asks again.
            KeycoveCore.lock()
        } catch {
            fail(.failed)
        }
    }

    /// (Not private: the save-password support in `SavePasswordSupport.swift` ends requests the same way.)
    func fail(_ code: ASExtensionError.Code) {
        KeycoveCore.lock()
        extensionContext.cancelRequest(withError: NSError(domain: ASExtensionErrorDomain, code: code.rawValue))
    }

    // MARK: The screen

    private func show(_ target: AutofillTarget) {
        let model = AutofillModel(
            target: target,
            pick: { [weak self] id in self?.complete(id) },
            cancel: { [weak self] in self?.fail(.userCanceled) }
        )
        host(AnyView(AutofillRoot(model: model)))
    }

    func host(_ root: AnyView) {
        hosting?.willMove(toParent: nil)
        hosting?.view.removeFromSuperview()
        hosting?.removeFromParent()
        let controller = UIHostingController(rootView: root)
        controller.view.backgroundColor = UIColor(red: 0.051, green: 0.051, blue: 0.078, alpha: 1)
        addChild(controller)
        controller.view.frame = view.bounds
        controller.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(controller.view)
        controller.didMove(toParent: self)
        hosting = controller
    }

    /// The sites the sign-in is for, as hosts.
    private static func hosts(of identifiers: [ASCredentialServiceIdentifier]) -> [String] {
        var hosts: [String] = []
        for identifier in identifiers {
            let host: String?
            switch identifier.type {
            case .domain: host = identifier.identifier
            case .URL: host = URL(string: identifier.identifier)?.host
            @unknown default: host = nil
            }
            if let host, !host.isEmpty, !hosts.contains(host) { hosts.append(host) }
        }
        return hosts
    }
}
