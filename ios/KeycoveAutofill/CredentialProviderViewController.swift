// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import AuthenticationServices
import SwiftUI
import UIKit
import KeycoveCore

/// Runs its own copy of the Rust vault, starting locked. After an unlock a short grace
/// (AutofillGrace) skips re-asking for the next field. Keys come from the shared Keychain group.
final class CredentialProviderViewController: ASCredentialProviderViewController {
    private var hosting: UIHostingController<AnyView>?
    private var model: AutofillModel?

    /// Also called on the system's Cancel: lock this process. A grace started by a fill persists.
    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        KeycoveCore.lock()
    }

    // MARK: The user picks a login

    override func prepareCredentialList(for serviceIdentifiers: [ASCredentialServiceIdentifier]) {
        Shared.startVault()
        show(AutofillTarget.list(domains: Self.sites(of: serviceIdentifiers)))
    }

    /// iOS 17 passkey sign-in: the site's passkeys first, then its logins.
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
            },
            verify: requestParameters.userVerificationPreference != .discouraged
        )
    }

    /// iOS 18 one-time code field.
    @available(iOSApplicationExtension 18.0, *)
    override func prepareOneTimeCodeCredentialList(for serviceIdentifiers: [ASCredentialServiceIdentifier]) {
        Shared.startVault()
        let domains = Self.sites(of: serviceIdentifiers)
        show(.codes(domains: domains), pick: { [weak self] id in self?.completeCode(id, on: domains) })
    }

    // MARK: Text for any field (iOS 18)

    /// "AutoFill › Passwords" in any app's text field (ProvidesTextToInsert). No secret is read
    /// before the pick.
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
        // The grace is an earlier check, not this one: a site that wants the user verified gets a new one.
        guard !Self.wantsUser(credentialRequest), AutofillGrace.resume() else {
            fail(.userInteractionRequired)
            return
        }
        perform(request)
    }

    /// Whether the site asked for the user to be verified (all but "discouraged").
    @available(iOSApplicationExtension 17.0, *)
    private static func wantsUser(_ request: ASCredentialRequest) -> Bool {
        guard let passkey = request as? ASPasskeyCredentialRequest else { return false }
        return passkey.userVerificationPreference != .discouraged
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
        show(
            .record(request.record), heading: heading,
            pick: { [weak self] _ in self?.perform(request) },
            verify: Self.wantsUser(credentialRequest)
        )
    }

    // MARK: Saving a new passkey (iOS 17)

    @available(iOSApplicationExtension 17.0, *)
    override func prepareInterface(forPasskeyRegistration registrationRequest: ASCredentialRequest) {
        guard let request = registrationRequest as? ASPasskeyCredentialRequest,
              let identity = request.credentialIdentity as? ASPasskeyCredentialIdentity else {
            fail(.failed)
            return
        }
        // The library refuses unsupported keys (ES256 only) and accounts that already have a passkey.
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
                guard let self else { return }
                self.register(PasskeyRequest(
                    rpId: rpId,
                    userName: identity.userName,
                    displayName: identity.userName,
                    userHandle: identity.userHandle,
                    clientDataHash: request.clientDataHash,
                    algorithms: algorithms,
                    excluded: excluded,
                    userVerified: self.verified
                ))
            },
            verify: Self.wantsUser(registrationRequest)
        )
    }

    // iOS 15/16 call these for passwords (no passkeys); iOS 17+ call the ASCredentialRequest ones.
    override func provideCredentialWithoutUserInteraction(for credentialIdentity: ASPasswordCredentialIdentity) {
        fillWithoutAsking(credentialIdentity)
    }

    override func prepareInterfaceToProvideCredential(for credentialIdentity: ASPasswordCredentialIdentity) {
        guard let record = credentialIdentity.recordIdentifier else {
            fail(.failed)
            return
        }
        Shared.startVault()
        let sites = Self.sites(of: [credentialIdentity.serviceIdentifier])
        show(AutofillTarget.record(record), pick: { [weak self] _ in self?.perform(.password(record: record, sites: sites)) })
    }

    override func prepareInterfaceForExtensionConfiguration() {
        host(AnyView(AutofillConfiguration { [weak self] in self?.extensionContext.completeExtensionConfigurationRequest() }))
    }

#if KEYCOVE_SAVE_PASSWORD_API
    // MARK: Saving a new password (iOS 26.2 and later)
    // Entry points must be declared here (they override ObjC methods); work is in SavePasswordSupport.
    // Names come from Bitwarden's extension, not Apple docs: verify on the 26.2 SDK (ios/README.md).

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

    private enum Request {
        /// `sites`: where the system suggested it; the item may have left them since.
        case password(record: String, sites: [String])
        case passkey(record: String?, credentialID: Data, rpId: String, clientDataHash: Data)
        case code(record: String, sites: [String])

        var record: String {
            switch self {
            case .password(let record, _), .code(let record, _): return record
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
            return .code(record: record, sites: sites(of: [identity.serviceIdentifier]))
        }
        if let identity = request.credentialIdentity as? ASPasswordCredentialIdentity, let record = identity.recordIdentifier {
            return .password(record: record, sites: sites(of: [identity.serviceIdentifier]))
        }
        return nil
    }

    private func perform(_ request: Request) {
        switch request {
        case .password(let record, let sites):
            guard Self.fits(record, sites, codes: false) else { return fail(.credentialIdentityNotFound) }
            complete(record)
        case .passkey(let record, let credentialID, let rpId, let hash):
            guard #available(iOSApplicationExtension 17.0, *) else { return fail(.failed) }
            completeAssertion(record: record, credentialID: credentialID, rpId: rpId, clientDataHash: hash)
        case .code(let record, let sites):
            guard Self.fits(record, sites, codes: true) else { return fail(.credentialIdentityNotFound) }
            completeCode(record)
        }
    }

    /// The system keeps its own list, which may be older than the vault: the item must still be there
    /// (not in the trash or archive) and belong to the site by its address.
    private static func fits(_ record: String, _ sites: [String], codes: Bool) -> Bool {
        let pages = sites.compactMap { KeycoveCore.pageFromAddress(text: $0) }
        guard !pages.isEmpty else { return false }
        do {
            let found = codes
                ? try KeycoveCore.findOneTimeCodesOn(pages: pages, packageName: nil)
                : try KeycoveCore.findLoginsOn(pages: pages, packageName: nil)
            guard found.contains(where: { $0.id == record }) else { return false }
            return try KeycoveCore.fillDoubt(id: record, pages: pages, packageName: nil, signer: nil, codes: codes) == nil
        } catch {
            return false
        }
    }

    /// Face ID or the master password was given for this request.
    private var verified: Bool { model?.fresh ?? false }

    /// The private key never leaves the Rust vault.
    @available(iOSApplicationExtension 17.0, *)
    private func completeAssertion(record: String?, credentialID: Data, rpId: String, clientDataHash: Data) {
        do {
            let signed = try KeycoveCore.passkeyAssert(
                id: record?.isEmpty == false ? record : nil,
                credentialId: credentialID,
                rpId: rpId,
                clientDataHash: clientDataHash,
                userVerified: verified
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
            // Signed in: no field follows, so the grace ends too.
            AutofillGrace.end()
        } catch {
            fail(.credentialIdentityNotFound)
        }
    }

    /// The library validates the request (key kind, no existing passkey for the account, names).
    @available(iOSApplicationExtension 17.0, *)
    private func register(_ request: PasskeyRequest) {
        do {
            let result = try KeycoveCore.passkeyRegister(request: request)
            guard let made = result.registration else {
                // excluded: a passkey exists for this account; unsupported: no key kind Keycove makes.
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
            AutofillGrace.end()
        } catch {
            fail(.failed)
        }
    }

    @available(iOSApplicationExtension 18.0, *)
    private func completeInsert(_ text: String) {
        extensionContext.completeRequest(withTextToInsert: text, completionHandler: nil)
        KeycoveCore.lock()
    }

    /// `domains`: where the code was picked; an addressless authenticator picked by name is bound there.
    private func completeCode(_ id: String, on domains: [String] = []) {
        guard #available(iOSApplicationExtension 18.0, *) else {
            fail(.failed)
            return
        }
        do {
            guard let code = try KeycoveCore.fillOneTimeCodeOn(id: id, pages: domains) else {
                fail(.credentialIdentityNotFound)
                return
            }
            extensionContext.completeOneTimeCodeRequest(using: ASOneTimeCodeCredential(code: code), completionHandler: nil)
            AutofillGrace.end()
        } catch {
            fail(.failed)
        }
    }

    /// Fills only within a recent unlock's grace; otherwise asks the system for the UI.
    private func fillWithoutAsking(_ identity: ASPasswordCredentialIdentity) {
        Shared.startVault()
        guard let record = identity.recordIdentifier, AutofillGrace.resume() else {
            fail(.userInteractionRequired)
            return
        }
        perform(.password(record: record, sites: Self.sites(of: [identity.serviceIdentifier])))
    }

    private func complete(_ id: String) {
        do {
            let credentials = try KeycoveCore.credentials(id: id, markUsed: true)
            let credential = ASPasswordCredential(user: credentials.username, password: credentials.password)
            extensionContext.completeRequest(withSelectedCredential: credential, completionHandler: nil)
            // Never kept open in this process; the grace reopens it for the next fill.
            KeycoveCore.lock()
        } catch {
            fail(.failed)
        }
    }

    /// Internal: SavePasswordSupport.swift ends requests the same way.
    func fail(_ code: ASExtensionError.Code) {
        if code == .failed || code == .credentialIdentityNotFound {
            Problems.note("autofill", "request", code: "\(ASExtensionErrorDomain):\(code.rawValue)")
        }
        AutofillGrace.end()
        extensionContext.cancelRequest(withError: NSError(domain: ASExtensionErrorDomain, code: code.rawValue))
    }

    // MARK: The screen

    /// `pick` defaults to filling the login; `passkey` is for passkey sign-ins;
    /// `insert` is for "AutoFill › Passwords". `verify`: asks even within the grace.
    private func show(
        _ target: AutofillTarget,
        heading: String? = nil,
        pick: ((String) -> Void)? = nil,
        passkey: ((PasskeyEntry) -> Void)? = nil,
        insert: ((String) -> Void)? = nil,
        verify: Bool = false
    ) {
        let model = AutofillModel(
            target: target,
            heading: heading,
            verify: verify,
            pick: pick ?? { [weak self] id in self?.complete(id) },
            pickPasskey: passkey ?? { _ in },
            insert: insert ?? { _ in },
            cancel: { [weak self] in self?.fail(.userCanceled) }
        )
        self.model = model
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

    /// Full URL when given, so the library knows the scheme (https logins never go to http pages)
    /// and ranks the closest address first.
    private static func sites(of identifiers: [ASCredentialServiceIdentifier]) -> [String] {
        var sites: [String] = []
        for identifier in identifiers {
            let site: String?
            switch identifier.type {
            // Associated domains are proven over https, and the app gives no scheme.
            case .domain:
                let name = identifier.identifier
                site = name.isEmpty || name.contains("://") ? name : "https://" + name
            case .URL: site = URL(string: identifier.identifier)?.host == nil ? nil : identifier.identifier
            default: site = nil
            }
            if let site, !site.isEmpty, !sites.contains(site) { sites.append(site) }
        }
        return sites
    }
}

/// One unlock covers fills for the next minute (password after username). A cancel ends it.
/// Each fill is a new process, so the vault key and deadline live in the Keychain (Keys.saveGrace).
@MainActor
enum AutofillGrace {
    static let seconds: UInt64 = 60

    /// Just unlocked in this process.
    static func start() {
        guard let key = try? KeycoveCore.vaultKey() else { return }
        Keys.saveGrace(vaultKey: key, seconds: seconds)
    }

    /// Opens the vault from a running grace. True when open.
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
