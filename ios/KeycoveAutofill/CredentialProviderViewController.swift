import AuthenticationServices
import SwiftUI
import UIKit
import KeycoveCore

/// Keycove as an AutoFill provider ("Settings → Passwords → AutoFill Passwords → Keycove"). The system opens this when the
/// person taps a sign-in field and picks Keycove, or one of its suggestions above the keyboard.
///
/// The vault is in this process's own copy of the Rust library: it starts locked, so a fill asks for Face ID / Touch ID
/// (or the master password) first. After that it stays open for a short while (`AutofillGrace`), so filling the
/// password right after the username doesn't ask again. The Secret Key and the biometric key come from the Keychain
/// group the app shares.
final class CredentialProviderViewController: ASCredentialProviderViewController {
    private var hosting: UIHostingController<AnyView>?

    /// The sheet went away (also when the system's own Cancel dismissed it): lock whatever was open in this process.
    /// A grace that a fill started stays for the next fill (`AutofillGrace`).
    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        KeycoveCore.lock()
    }

    // MARK: The person picks a login

    override func prepareCredentialList(for serviceIdentifiers: [ASCredentialServiceIdentifier]) {
        Shared.startVault()
        show(AutofillTarget.list(domains: Self.sites(of: serviceIdentifiers)))
    }

    /// A passkey sign-in where the person picks (iOS 17): the site's passkeys first, then its logins.
    @available(iOSApplicationExtension 17.0, *)
    override func prepareCredentialList(
        for serviceIdentifiers: [ASCredentialServiceIdentifier],
        requestParameters: ASPasskeyCredentialRequestParameters
    ) {
        Shared.startVault()
        let rpId = requestParameters.relyingPartyIdentifier
        let hash = requestParameters.clientDataHash
        var domains = Self.sites(of: serviceIdentifiers)
        if domains.isEmpty { domains = [rpId] }
        show(
            .passkeys(rpId: rpId, domains: domains, allowed: requestParameters.allowedCredentials),
            passkey: { [weak self] passkey in
                self?.completeAssertion(record: passkey.id, credentialID: passkey.credentialId, rpId: rpId, clientDataHash: hash)
            }
        )
    }

    /// A one-time code field (iOS 18): the logins and authenticators with a code for the site.
    @available(iOSApplicationExtension 18.0, *)
    override func prepareOneTimeCodeCredentialList(for serviceIdentifiers: [ASCredentialServiceIdentifier]) {
        Shared.startVault()
        show(.codes(domains: Self.sites(of: serviceIdentifiers)), pick: { [weak self] id in self?.completeCode(id) })
    }

    // MARK: Text for any field (iOS 18)

    /// "AutoFill › Passwords" in a text field's menu, in any app (the capability `ProvidesTextToInsert`): every login,
    /// searchable; the person picks one, then its username, password or current one-time code goes into the field
    /// (`AutofillModel.offerText`). No secret is read before the pick.
    @available(iOSApplicationExtension 18.0, *)
    override func prepareInterfaceForUserChoosingTextToInsert() {
        Shared.startVault()
        show(.insert, heading: L("ios_insert_unlock"), insert: { [weak self] text in self?.completeInsert(text) })
    }

    // MARK: The system asks for one login, passkey or code (a suggestion above the keyboard)

    @available(iOSApplicationExtension 17.0, *)
    override func provideCredentialWithoutUserInteraction(for credentialRequest: ASCredentialRequest) {
        Shared.startVault()
        guard let request = Self.request(credentialRequest) else {
            fail(.credentialIdentityNotFound)
            return
        }
        guard AutofillGrace.resume() else {
            fail(.userInteractionRequired)
            return
        }
        perform(request)
    }

    @available(iOSApplicationExtension 17.0, *)
    override func prepareInterfaceToProvideCredential(for credentialRequest: ASCredentialRequest) {
        guard let request = Self.request(credentialRequest) else {
            fail(.credentialIdentityNotFound)
            return
        }
        Shared.startVault()
        let heading: String?
        switch request {
        case .password: heading = nil
        case .passkey(_, _, let rpId, _): heading = L("passkey_unlock_to_sign_in", rpId)
        case .code: heading = L("otp_unlock_to_fill", credentialRequest.credentialIdentity.serviceIdentifier.identifier)
        }
        show(.record(request.record), heading: heading, pick: { [weak self] _ in self?.perform(request) })
    }

    // MARK: Saving a new passkey (iOS 17)

    /// The site asked to create a passkey and the person chose Keycove: unlock, then make it, save it and hand the public
    /// part to the site.
    @available(iOSApplicationExtension 17.0, *)
    override func prepareInterface(forPasskeyRegistration registrationRequest: ASCredentialRequest) {
        guard let request = registrationRequest as? ASPasskeyCredentialRequest,
              let identity = request.credentialIdentity as? ASPasskeyCredentialIdentity else {
            fail(.failed)
            return
        }
        // What the site accepts and already has: the library refuses (ES256 keys only; one passkey per account).
        let algorithms = request.supportedAlgorithms.map { Int64($0.rawValue) }
        var excluded: [Data] = []
        if #available(iOSApplicationExtension 18.0, *) {
            excluded = (request.excludedCredentials ?? []).map(\.credentialID)
        }
        Shared.startVault()
        let rpId = identity.relyingPartyIdentifier
        show(
            .record(""),
            heading: L("passkey_unlock_to_save", rpId),
            pick: { [weak self] _ in
                self?.register(PasskeyRequest(
                    rpId: rpId,
                    userName: identity.userName,
                    displayName: identity.userName,
                    userHandle: identity.userHandle,
                    clientDataHash: request.clientDataHash,
                    algorithms: algorithms,
                    excluded: excluded
                ))
            }
        )
    }

    // iOS 15 and 16 call these for a password (they have no passkeys); iOS 17 and later call the `ASCredentialRequest` ones.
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

    /// What the system asked for by a suggestion's identity.
    private enum Request {
        case password(record: String)
        case passkey(record: String?, credentialID: Data, rpId: String, clientDataHash: Data)
        case code(record: String)

        var record: String {
            switch self {
            case .password(let record), .code(let record): return record
            case .passkey(let record, _, _, _): return record ?? ""
            }
        }
    }

    @available(iOSApplicationExtension 17.0, *)
    private static func request(_ request: ASCredentialRequest) -> Request? {
        if let passkey = request as? ASPasskeyCredentialRequest,
           let identity = passkey.credentialIdentity as? ASPasskeyCredentialIdentity {
            return .passkey(
                record: identity.recordIdentifier,
                credentialID: identity.credentialID,
                rpId: identity.relyingPartyIdentifier,
                clientDataHash: passkey.clientDataHash
            )
        }
        if #available(iOSApplicationExtension 18.0, *),
           let identity = request.credentialIdentity as? ASOneTimeCodeCredentialIdentity,
           let record = identity.recordIdentifier {
            return .code(record: record)
        }
        if let identity = request.credentialIdentity as? ASPasswordCredentialIdentity, let record = identity.recordIdentifier {
            return .password(record: record)
        }
        return nil
    }

    private func perform(_ request: Request) {
        switch request {
        case .password(let record): complete(record)
        case .passkey(let record, let credentialID, let rpId, let hash):
            guard #available(iOSApplicationExtension 17.0, *) else { return fail(.failed) }
            completeAssertion(record: record, credentialID: credentialID, rpId: rpId, clientDataHash: hash)
        case .code(let record): completeCode(record)
        }
    }

    /// Signs in with a passkey: the signature is made in the Rust vault, the private key never leaves it.
    @available(iOSApplicationExtension 17.0, *)
    private func completeAssertion(record: String?, credentialID: Data, rpId: String, clientDataHash: Data) {
        do {
            let signed = try KeycoveCore.passkeyAssert(
                id: record?.isEmpty == false ? record : nil,
                credentialId: credentialID,
                rpId: rpId,
                clientDataHash: clientDataHash
            )
            let credential = ASPasskeyAssertionCredential(
                userHandle: signed.userHandle,
                relyingParty: signed.rpId,
                signature: signed.signature,
                clientDataHash: clientDataHash,
                authenticatorData: signed.authenticatorData,
                credentialID: signed.credentialId
            )
            extensionContext.completeAssertionRequest(using: credential, completionHandler: nil)
            KeycoveCore.lock()
        } catch {
            fail(.credentialIdentityNotFound)
        }
    }

    /// Makes and saves a new passkey, tells the system's AutoFill about it, and hands the site its public part. The
    /// library checks the request (a key kind Keycove makes, an account it has no passkey for yet, the names).
    @available(iOSApplicationExtension 17.0, *)
    private func register(_ request: PasskeyRequest) {
        do {
            let result = try KeycoveCore.passkeyRegister(request: request)
            guard let made = result.registration else {
                // `excluded`: Keycove has a passkey for this account already; `unsupported`: the site takes no key kind
                // Keycove makes.
                guard result.outcome == "excluded" else { return fail(.failed) }
                if #available(iOSApplicationExtension 18.0, *) {
                    fail(.matchedExcludedCredential)
                } else {
                    fail(.failed)
                }
                return
            }
            let identity = ASPasskeyCredentialIdentity(
                relyingPartyIdentifier: made.rpId,
                userName: request.userName,
                credentialID: made.credentialId,
                userHandle: request.userHandle,
                recordIdentifier: made.id
            )
            ASCredentialIdentityStore.shared.saveCredentialIdentities([identity]) { _, _ in }
            let credential = ASPasskeyRegistrationCredential(
                relyingParty: made.rpId,
                clientDataHash: request.clientDataHash,
                credentialID: made.credentialId,
                attestationObject: made.attestationObject
            )
            extensionContext.completeRegistrationRequest(using: credential, completionHandler: nil)
            KeycoveCore.lock()
        } catch {
            fail(.failed)
        }
    }

    /// Puts text the person chose into the field (iOS 18).
    @available(iOSApplicationExtension 18.0, *)
    private func completeInsert(_ text: String) {
        extensionContext.completeRequest(withTextToInsert: text, completionHandler: nil)
        KeycoveCore.lock()
    }

    /// Fills a one-time code (iOS 18).
    private func completeCode(_ id: String) {
        guard #available(iOSApplicationExtension 18.0, *) else {
            fail(.failed)
            return
        }
        do {
            guard let code = try KeycoveCore.fillOneTimeCode(id: id) else {
                fail(.credentialIdentityNotFound)
                return
            }
            extensionContext.completeOneTimeCodeRequest(using: ASOneTimeCodeCredential(code: code), completionHandler: nil)
            KeycoveCore.lock()
        } catch {
            fail(.failed)
        }
    }

    /// Only within the grace of a recent unlock; otherwise the system is told to show the interface.
    private func fillWithoutAsking(_ record: String?) {
        Shared.startVault()
        guard let record, AutofillGrace.resume() else {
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
            // This process never keeps it open; the grace (if any) opens it again for the next fill.
            KeycoveCore.lock()
        } catch {
            fail(.failed)
        }
    }

    /// (Not private: the save-password support in `SavePasswordSupport.swift` ends requests the same way.)
    func fail(_ code: ASExtensionError.Code) {
        AutofillGrace.end()
        extensionContext.cancelRequest(withError: NSError(domain: ASExtensionErrorDomain, code: code.rawValue))
    }

    // MARK: The screen

    /// `pick` defaults to filling the login picked; `passkey` runs for a passkey picked in a passkey sign-in; `insert` puts
    /// text into the field, for "AutoFill › Passwords".
    private func show(
        _ target: AutofillTarget,
        heading: String? = nil,
        pick: ((String) -> Void)? = nil,
        passkey: ((PasskeyEntry) -> Void)? = nil,
        insert: ((String) -> Void)? = nil
    ) {
        let model = AutofillModel(
            target: target,
            heading: heading,
            pick: pick ?? { [weak self] id in self?.complete(id) },
            pickPasskey: passkey ?? { _ in },
            insert: insert ?? { _ in },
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

    /// The sites the sign-in is for: a host, or the page's whole address when the system gives one, so the library knows its
    /// scheme (a login saved for an https address is never offered on an http page) and ranks the closest address first.
    private static func sites(of identifiers: [ASCredentialServiceIdentifier]) -> [String] {
        var sites: [String] = []
        for identifier in identifiers {
            let site: String?
            switch identifier.type {
            case .domain: site = identifier.identifier
            case .URL: site = URL(string: identifier.identifier)?.host == nil ? nil : identifier.identifier
            @unknown default: site = nil
            }
            if let site, !site.isEmpty, !sites.contains(site) { sites.append(site) }
        }
        return sites
    }
}

/// After the person unlocks for a fill, the next fills of the following minute don't ask again (the password field after
/// the username field, or the next page of a sign-in). Each fill runs in a new extension process, so the vault key is kept
/// in the Keychain (`Keys.saveGrace`) with its deadline rather than in memory. A cancel ends it.
@MainActor
enum AutofillGrace {
    static let seconds: TimeInterval = 60

    /// The person just unlocked in this process (Face ID / Touch ID or the master password).
    static func start() {
        guard let key = try? KeycoveCore.vaultKey() else { return }
        Keys.saveGrace(vaultKey: key, until: Date().addingTimeInterval(seconds))
    }

    /// Opens this process's vault from the grace, if one is running. True when the vault is open.
    static func resume() -> Bool {
        if KeycoveCore.isUnlocked() { return true }
        guard let key = Keys.graceKey() else { return false }
        do {
            try KeycoveCore.unlockWithKey(key: key)
            return true
        } catch {
            Keys.clearGrace()
            return false
        }
    }

    static func end() {
        Keys.clearGrace()
        KeycoveCore.lock()
    }
}
