// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import CryptoKit
import Foundation

/// Seals what the iPhone sends its watch: WatchConnectivity keeps the last context in a file on both.
/// The watch makes an X25519 key, keeps it in its Keychain and sends the public half; the iPhone seals
/// each context to it with a key of its own used once, so nothing on the iPhone opens it again.
/// Compiled into the app and the watch app.
enum WatchSeal {
    private static let label = Data("keycove/v1/watch-context".utf8)

    /// The sender's public key (32 bytes), then the sealed box.
    static func seal(_ data: Data, to watch: Data) throws -> Data {
        let recipient = try Curve25519.KeyAgreement.PublicKey(rawRepresentation: watch)
        let once = Curve25519.KeyAgreement.PrivateKey()
        let sender = once.publicKey.rawRepresentation
        let key = derive(try once.sharedSecretFromKeyAgreement(with: recipient), sender: sender, watch: watch)
        return sender + (try ChaChaPoly.seal(data, using: key, authenticating: label).combined)
    }

    static func open(_ sealed: Data, with own: Curve25519.KeyAgreement.PrivateKey) throws -> Data {
        // Re-based: a slice keeps its parent's indices.
        let sealed = Data(sealed)
        guard sealed.count > 32 else { throw CryptoKitError.incorrectParameterSize }
        let sender = Data(sealed.prefix(32))
        let secret = try own.sharedSecretFromKeyAgreement(with: Curve25519.KeyAgreement.PublicKey(rawRepresentation: sender))
        let key = derive(secret, sender: sender, watch: own.publicKey.rawRepresentation)
        return try ChaChaPoly.open(ChaChaPoly.SealedBox(combined: Data(sealed.dropFirst(32))), using: key, authenticating: label)
    }

    private static func derive(_ secret: SharedSecret, sender: Data, watch: Data) -> SymmetricKey {
        secret.hkdfDerivedSymmetricKey(using: SHA256.self, salt: sender + watch, sharedInfo: label, outputByteCount: 32)
    }
}
