import Foundation
import AuthenticationServices
import CryptoKit
import Security
import UIKit
import KeycoveCore

enum GoogleAuthError: LocalizedError {
    /// The build has no Google client id (`GOOGLE_IOS_CLIENT_ID_PREFIX` in project.yml).
    case notConfigured
    case failed(String)

    var errorDescription: String? {
        switch self {
        case .notConfigured: return L("drive_not_configured")
        case .failed(let message): return message
        }
    }
}

/// Access to the hidden Drive app folder: OAuth 2.0 for iOS apps (authorization code with PKCE, no client secret)
/// through the system's web sign-in sheet. The person picks an account and allows it once; the refresh token
/// (Keychain, this device only) then hands out access tokens without asking, until Google withdraws it.
///
/// Cancelling the sheet throws `CancellationError`, with no message to show.
@MainActor
final class GoogleAuth: NSObject {
    static let shared = GoogleAuth()

    private static let scope = "https://www.googleapis.com/auth/drive.appdata email"
    private static let authorizeURL = "https://accounts.google.com/o/oauth2/v2/auth"
    private static let tokenURL = "https://oauth2.googleapis.com/token"
    private static let revokeURL = "https://oauth2.googleapis.com/revoke"

    private var session: ASWebAuthenticationSession?
    private var access: (token: String, expires: Date)?

    private override init() {}

    // MARK: Configuration

    /// The client id's own part, `123456-abc` of `123456-abc.apps.googleusercontent.com` (Info.plist `GoogleClientIDPrefix`).
    private var prefix: String {
        let value = (Bundle.main.object(forInfoDictionaryKey: "GoogleClientIDPrefix") as? String ?? "")
            .trimmingCharacters(in: .whitespaces)
        // An unset build setting leaves its own name in the plist.
        return value.hasPrefix("$(") ? "" : value
    }

    var configured: Bool { !prefix.isEmpty }
    private var clientID: String { "\(prefix).apps.googleusercontent.com" }
    private var redirectScheme: String { "com.googleusercontent.apps.\(prefix)" }
    private var redirectURI: String { "\(redirectScheme):/oauth2redirect" }

    // MARK: Signing in

    /// Shows Google's sign-in sheet and returns an access token.
    func signIn() async throws -> String {
        guard configured else { throw GoogleAuthError.notConfigured }
        let verifier = Self.randomURLSafe(32)
        let challenge = Self.base64URL(Data(SHA256.hash(data: Data(verifier.utf8))))
        let state = Self.randomURLSafe(16)
        var components = URLComponents(string: Self.authorizeURL)!
        components.queryItems = [
            URLQueryItem(name: "client_id", value: clientID),
            URLQueryItem(name: "redirect_uri", value: redirectURI),
            URLQueryItem(name: "response_type", value: "code"),
            URLQueryItem(name: "scope", value: Self.scope),
            URLQueryItem(name: "code_challenge", value: challenge),
            URLQueryItem(name: "code_challenge_method", value: "S256"),
            URLQueryItem(name: "state", value: state),
            // Asked by hand: let the person pick the account, and have Google hand out a refresh token again.
            URLQueryItem(name: "prompt", value: "select_account consent"),
        ]
        let callback = try await present(components.url!)
        let items = URLComponents(url: callback, resolvingAgainstBaseURL: false)?.queryItems ?? []
        func value(_ name: String) -> String? { items.first { $0.name == name }?.value }
        if let error = value("error") {
            if error == "access_denied" { throw CancellationError() }
            throw GoogleAuthError.failed(L("drive_sign_in_failed", error))
        }
        guard value("state") == state, let code = value("code") else {
            throw GoogleAuthError.failed(L("drive_sign_in_failed", "state"))
        }
        let tokens: Tokens
        do {
            tokens = try await exchange([
                "client_id": clientID,
                "code": code,
                "code_verifier": verifier,
                "grant_type": "authorization_code",
                "redirect_uri": redirectURI,
            ])
        } catch let refused as TokenRefused {
            throw GoogleAuthError.failed(L("drive_sign_in_failed", refused.code))
        }
        if let refresh = tokens.refresh { SyncKeys.saveRefreshToken(refresh) }
        access = (tokens.access, Date().addingTimeInterval(tokens.expiresIn))
        return tokens.access
    }

    private func present(_ url: URL) async throws -> URL {
        let scheme = redirectScheme
        return try await withCheckedThrowingContinuation { continuation in
            let session = ASWebAuthenticationSession(url: url, callbackURLScheme: scheme) { callback, error in
                if let callback {
                    continuation.resume(returning: callback)
                } else if let error = error as? ASWebAuthenticationSessionError, error.code == .canceledLogin {
                    continuation.resume(throwing: CancellationError())
                } else {
                    continuation.resume(throwing: GoogleAuthError.failed(
                        L("drive_sign_in_failed", "\((error as NSError?)?.code ?? 0)")
                    ))
                }
            }
            session.presentationContextProvider = self
            session.prefersEphemeralWebBrowserSession = false
            self.session = session
            if !session.start() {
                continuation.resume(throwing: GoogleAuthError.failed(L("drive_sign_in_failed", "start")))
            }
        }
    }

    // MARK: Tokens

    /// A fresh access token without asking the person, or nil when they have to allow access again.
    func accessToken() async throws -> String? {
        if let access, access.expires > Date().addingTimeInterval(60) { return access.token }
        guard configured, let refresh = SyncKeys.refreshToken() else { return nil }
        do {
            let tokens = try await exchange([
                "client_id": clientID,
                "grant_type": "refresh_token",
                "refresh_token": refresh,
            ])
            if let new = tokens.refresh { SyncKeys.saveRefreshToken(new) }
            access = (tokens.access, Date().addingTimeInterval(tokens.expiresIn))
            return tokens.access
        } catch let refused as TokenRefused where refused.code == "invalid_grant" {
            // Access withdrawn at Google (or the grant expired): ask again.
            SyncKeys.clearRefreshToken()
            access = nil
            return nil
        }
    }

    /// A new access token in place of one Google refused (401).
    func renewed(refused: String) async throws -> String? {
        if access?.token == refused { access = nil }
        return try await accessToken()
    }

    /// Another profile is in use, maybe with another Google account: the access token held for the last one is dropped (its
    /// refresh token stays with that profile).
    func forgetAccess() {
        access = nil
    }

    /// Withdraws Keycove's access at Google and forgets the tokens. Best effort.
    func revokeAndForget() async {
        let token = SyncKeys.refreshToken() ?? access?.token
        SyncKeys.clearRefreshToken()
        access = nil
        guard let token else { return }
        var request = URLRequest(url: URL(string: Self.revokeURL)!)
        request.httpMethod = "POST"
        request.timeoutInterval = 10
        request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        request.httpBody = Data("token=\(Self.formEncode(token))".utf8)
        _ = try? await URLSession.shared.data(for: request)
    }

    private struct Tokens {
        var access: String
        var expiresIn: TimeInterval
        var refresh: String?
    }

    private struct TokenRefused: Error {
        var code: String
    }

    private func exchange(_ form: [String: String]) async throws -> Tokens {
        var request = URLRequest(url: URL(string: Self.tokenURL)!)
        request.httpMethod = "POST"
        request.timeoutInterval = 30
        request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        request.httpBody = Data(form.map { "\($0.key)=\(Self.formEncode($0.value))" }.joined(separator: "&").utf8)
        let (data, response) = try await URLSession.shared.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        let json = (try? JSONSerialization.jsonObject(with: data) as? [String: Any]) ?? [:]
        guard (200...299).contains(status), let access = json["access_token"] as? String else {
            let code = json["error"] as? String ?? "\(status)"
            if status == 400 || status == 401 { throw TokenRefused(code: code) }
            throw GoogleAuthError.failed(L("drive_sign_in_failed", code))
        }
        return Tokens(
            access: access,
            expiresIn: (json["expires_in"] as? NSNumber)?.doubleValue ?? 3000,
            refresh: json["refresh_token"] as? String
        )
    }

    // MARK: Encoding

    private static func randomURLSafe(_ bytes: Int) -> String {
        var data = Data(count: bytes)
        let status = data.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, bytes, $0.baseAddress!) }
        if status != errSecSuccess { data = Data((0..<bytes).map { _ in UInt8.random(in: 0...255) }) }
        return base64URL(data)
    }

    private static func base64URL(_ data: Data) -> String {
        data.base64EncodedString()
            .replacingOccurrences(of: "+", with: "-")
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
    }

    private static func formEncode(_ text: String) -> String {
        let allowed = CharacterSet(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~")
        return text.addingPercentEncoding(withAllowedCharacters: allowed) ?? text
    }
}

extension GoogleAuth: ASWebAuthenticationPresentationContextProviding {
    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        let windows = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap { $0.windows }
        return windows.first { $0.isKeyWindow } ?? windows.first ?? ASPresentationAnchor()
    }
}

/// Google's access tokens for the shared sync engine's Drive store (`googleDriveStore`), from the sign-in above. The engine
/// calls it on the sync thread and waits; `GoogleAuth` itself works on the main thread, which never waits for the sync
/// thread, so this can't deadlock.
final class GoogleTokenSource: GoogleTokens, @unchecked Sendable {
    func accessToken(refused: String?) throws -> String {
        let token: String?
        do {
            token = try blocking { @MainActor in
                if let refused { return try await GoogleAuth.shared.renewed(refused: refused) }
                return try await GoogleAuth.shared.accessToken()
            }
        } catch let failed as URLError {
            throw StoreError.Offline(reason: failed.localizedDescription)
        } catch {
            throw StoreError.Api(status: 0, detail: describe(error))
        }
        // No refresh token, or Google withdrew it: the person has to allow access again.
        guard let token else { throw StoreError.SignedOut }
        return token
    }
}
