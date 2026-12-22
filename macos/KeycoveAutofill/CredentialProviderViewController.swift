// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import AppKit
import AuthenticationServices
import SwiftUI

final class CredentialProviderViewController: ASCredentialProviderViewController {
    override func loadView() {
        view = NSView(frame: NSRect(x: 0, y: 0, width: 400, height: 440))
        preferredContentSize = NSSize(width: 400, height: 440)
    }

    // MARK: Passwords

    override func prepareCredentialList(for serviceIdentifiers: [ASCredentialServiceIdentifier]) {
        show(url: Self.page(of: serviceIdentifiers), request: .password(record: nil))
    }

    override func prepareInterfaceToProvideCredential(for credentialIdentity: ASPasswordCredentialIdentity) {
        show(url: Self.page(of: [credentialIdentity.serviceIdentifier]), request: .password(record: credentialIdentity.recordIdentifier))
    }

    /// The vault is open only in the app process, so the sheet always shows (it fills at once if unlocked).
    override func provideCredentialWithoutUserInteraction(for credentialIdentity: ASPasswordCredentialIdentity) {
        needsInteraction()
    }

    // MARK: Passkeys and one-time codes (macOS 14 and 15)

    /// Passkey sign-in (maybe with a password): the site's passkeys, then its logins.
    @available(macOS 14.0, *)
    override func prepareCredentialList(
        for serviceIdentifiers: [ASCredentialServiceIdentifier],
        requestParameters: ASPasskeyCredentialRequestParameters
    ) {
        let rp = requestParameters.relyingPartyIdentifier
        let url = serviceIdentifiers.isEmpty ? "https://" + rp : Self.page(of: serviceIdentifiers)
        show(url: url, request: .passkey(
            rp: rp,
            clientDataHash: requestParameters.clientDataHash,
            allowed: requestParameters.allowedCredentials,
            credentialID: nil
        ), verify: requestParameters.userVerificationPreference != .discouraged)
    }

    @available(macOS 14.0, *)
    override func prepareInterfaceToProvideCredential(for credentialRequest: ASCredentialRequest) {
        if let request = credentialRequest as? ASPasskeyCredentialRequest,
           let identity = request.credentialIdentity as? ASPasskeyCredentialIdentity {
            show(url: "https://" + identity.relyingPartyIdentifier, request: .passkey(
                rp: identity.relyingPartyIdentifier,
                clientDataHash: request.clientDataHash,
                allowed: [],
                credentialID: identity.credentialID
            ), verify: request.userVerificationPreference != .discouraged)
            return
        }
        if #available(macOS 15.0, *),
           let request = credentialRequest as? ASOneTimeCodeCredentialRequest,
           let identity = request.credentialIdentity as? ASOneTimeCodeCredentialIdentity {
            show(url: Self.page(of: [identity.serviceIdentifier]), request: .oneTimeCode(record: identity.recordIdentifier))
            return
        }
        if let identity = credentialRequest.credentialIdentity as? ASPasswordCredentialIdentity {
            show(url: Self.page(of: [identity.serviceIdentifier]), request: .password(record: identity.recordIdentifier))
            return
        }
        failed()
    }

    @available(macOS 14.0, *)
    override func provideCredentialWithoutUserInteraction(for credentialRequest: ASCredentialRequest) {
        needsInteraction()
    }

    @available(macOS 14.0, *)
    override func prepareInterface(forPasskeyRegistration registrationRequest: ASCredentialRequest) {
        guard let request = registrationRequest as? ASPasskeyCredentialRequest,
              let identity = request.credentialIdentity as? ASPasskeyCredentialIdentity else {
            failed()
            return
        }
        // The shared `passkey::register` decides: ES256 only, and it refuses an account that has a passkey.
        var excluded: [Data] = []
        if #available(macOS 15.0, *) {
            excluded = (request.excludedCredentials ?? []).map(\.credentialID)
        }
        show(url: "https://" + identity.relyingPartyIdentifier, request: .register(
            rp: identity.relyingPartyIdentifier,
            userName: identity.userName,
            // The system hands no display name; the account name stands in, as on iOS.
            displayName: identity.userName,
            userHandle: identity.userHandle,
            clientDataHash: request.clientDataHash,
            algorithms: request.supportedAlgorithms.map(\.rawValue),
            excluded: excluded
        ), verify: request.userVerificationPreference != .discouraged)
    }

    /// The site's logins that have an authenticator.
    @available(macOS 15.0, *)
    override func prepareOneTimeCodeCredentialList(for serviceIdentifiers: [ASCredentialServiceIdentifier]) {
        show(url: Self.page(of: serviceIdentifiers), request: .oneTimeCode(record: nil))
    }

    // MARK: The sheet

    private func show(url: String, request: AutofillRequest, verify: Bool = true) {
        let model = AutofillModel(
            url: url,
            request: request,
            verify: verify,
            finish: { [weak self] outcome in self?.finish(outcome) },
            cancel: { [weak self] in
                self?.extensionContext.cancelRequest(withError: NSError(
                    domain: ASExtensionErrorDomain,
                    code: ASExtensionError.userCanceled.rawValue
                ))
            }
        )
        let host = NSHostingView(rootView: AutofillRoot(model: model))
        host.frame = view.bounds
        host.autoresizingMask = [.width, .height]
        view.subviews.forEach { $0.removeFromSuperview() }
        view.addSubview(host)
    }

    private func finish(_ outcome: AutofillOutcome) {
        switch outcome {
        case .password(let credential):
            extensionContext.completeRequest(withSelectedCredential: credential, completionHandler: nil)
        case .assertion(let assertion):
            if #available(macOS 14.0, *) {
                extensionContext.completeAssertionRequest(using: ASPasskeyAssertionCredential(
                    userHandle: assertion.userHandle,
                    relyingParty: assertion.rp,
                    signature: assertion.signature,
                    clientDataHash: assertion.clientDataHash,
                    authenticatorData: assertion.authenticatorData,
                    credentialID: assertion.credentialID
                ))
            }
        case .registration(let registration):
            if #available(macOS 14.0, *) {
                extensionContext.completeRegistrationRequest(using: ASPasskeyRegistrationCredential(
                    relyingParty: registration.rp,
                    clientDataHash: registration.clientDataHash,
                    credentialID: registration.credentialID,
                    attestationObject: registration.attestationObject
                ))
            }
        case .code(let code):
            if #available(macOS 15.0, *) {
                extensionContext.completeOneTimeCodeRequest(using: ASOneTimeCodeCredential(code: code))
            }
        }
    }

    private func needsInteraction() {
        extensionContext.cancelRequest(withError: NSError(
            domain: ASExtensionErrorDomain,
            code: ASExtensionError.userInteractionRequired.rawValue
        ))
    }

    private func failed() {
        extensionContext.cancelRequest(withError: NSError(domain: ASExtensionErrorDomain, code: ASExtensionError.failed.rawValue))
    }

    /// A URL identifier as is; a domain as `https://domain`.
    private static func page(of identifiers: [ASCredentialServiceIdentifier]) -> String {
        guard let first = identifiers.first else { return "" }
        switch first.type {
        case .URL: return first.identifier
        default: return "https://" + first.identifier
        }
    }
}
