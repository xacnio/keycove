import Foundation
import CryptoKit

/// A time-based one-time code (RFC 6238), made from the parts the iPhone's core read from the code's link, or (an older
/// iPhone build) from the `otpauth://totp/...` link itself. The watch computes its codes itself; the vault never runs here.
struct Totp {
    enum Algorithm { case sha1, sha256, sha512 }

    let secret: Data
    let algorithm: Algorithm
    let digits: Int
    let period: Int

    /// Parses `otpauth://totp/Label?secret=...&algorithm=...&digits=...&period=...`; nil when it isn't one, or when it is
    /// one the vault's own reading refuses (`keycove_core::totp`): 6 to 10 digits, a period of 1 to 3600 seconds, SHA-1,
    /// SHA-256 or SHA-512. (The watch has no core: the rules are kept here by hand.)
    init?(uri: String) {
        guard let components = URLComponents(string: uri.trimmingCharacters(in: .whitespaces)),
              components.scheme?.lowercased() == "otpauth",
              components.host?.lowercased() == "totp" else { return nil }
        var query: [String: String] = [:]
        for item in components.queryItems ?? [] {
            if let value = item.value { query[item.name.lowercased()] = value }
        }
        guard let encoded = query["secret"], let secret = Totp.base32(encoded), !secret.isEmpty,
              let algorithm = Totp.hash(named: query["algorithm"]) else { return nil }
        self.algorithm = algorithm
        // A value that isn't a number is refused too, not taken as the default.
        var digits = 6
        if let text = query["digits"] {
            guard let value = Int(text) else { return nil }
            digits = value
        }
        var period = 30
        if let text = query["period"] {
            guard let value = Int(text) else { return nil }
            period = value
        }
        guard (6...10).contains(digits), (1...3600).contains(period) else { return nil }
        self.secret = secret
        self.digits = digits
        self.period = period
    }

    /// From the parts the iPhone sends (its core read them from the link): the secret in base32, `SHA1`, `SHA256` or
    /// `SHA512`, the digits and the period; nil when they are not ones the vault takes (as for a link).
    init?(secret encoded: String, algorithm name: String, digits: Int, period: Int) {
        guard let secret = Totp.base32(encoded), !secret.isEmpty, let algorithm = Totp.hash(named: name),
              (6...10).contains(digits), (1...3600).contains(period) else { return nil }
        self.secret = secret
        self.algorithm = algorithm
        self.digits = digits
        self.period = period
    }

    /// The hash a name stands for (none: SHA-1); nil for one the vault doesn't take.
    private static func hash(named name: String?) -> Algorithm? {
        switch name?.uppercased() {
        case nil, "SHA1": return .sha1
        case "SHA256": return .sha256
        case "SHA512": return .sha512
        default: return nil
        }
    }

    /// The code at a moment, padded with zeros to its length.
    func code(at date: Date) -> String {
        let counter = UInt64(max(0, date.timeIntervalSince1970)) / UInt64(period)
        var big = counter.bigEndian
        let message = Data(bytes: &big, count: MemoryLayout<UInt64>.size)
        let key = SymmetricKey(data: secret)
        let mac: [UInt8]
        switch algorithm {
        case .sha1: mac = Array(HMAC<Insecure.SHA1>.authenticationCode(for: message, using: key))
        case .sha256: mac = Array(HMAC<SHA256>.authenticationCode(for: message, using: key))
        case .sha512: mac = Array(HMAC<SHA512>.authenticationCode(for: message, using: key))
        }
        // Dynamic truncation (RFC 4226 §5.3).
        let offset = Int(mac[mac.count - 1] & 0x0f)
        let value = (UInt64(mac[offset] & 0x7f) << 24) | (UInt64(mac[offset + 1]) << 16)
            | (UInt64(mac[offset + 2]) << 8) | UInt64(mac[offset + 3])
        var modulus: UInt64 = 1
        for _ in 0..<digits { modulus *= 10 }
        let text = String(value % modulus)
        return String(repeating: "0", count: max(0, digits - text.count)) + text
    }

    /// Seconds until the code changes.
    func remaining(at date: Date) -> Double {
        let seconds = date.timeIntervalSince1970
        return Double(period) - seconds.truncatingRemainder(dividingBy: Double(period))
    }

    /// RFC 4648 base32, case and padding and spaces forgiven.
    static func base32(_ text: String) -> Data? {
        let alphabet = Array("ABCDEFGHIJKLMNOPQRSTUVWXYZ234567")
        var lookup: [Character: UInt32] = [:]
        for (index, char) in alphabet.enumerated() { lookup[char] = UInt32(index) }
        var bytes: [UInt8] = []
        var buffer: UInt32 = 0
        var bits = 0
        for char in text.uppercased() where char != "=" && char != " " && char != "-" {
            guard let value = lookup[char] else { return nil }
            buffer = (buffer << 5) | value
            bits += 5
            if bits >= 8 {
                bits -= 8
                bytes.append(UInt8((buffer >> UInt32(bits)) & 0xff))
            }
        }
        return Data(bytes)
    }
}

/// A code in even groups, as every app shows it (`keycove_core::totp::group_code`, kept here by hand): up to 4 digits
/// whole; longer ones in groups of at most 4, as even as can be, the longer groups last. "123456" → "123 456",
/// "1234567" → "123 4567", "12345678" → "1234 5678", "1234567890" → "123 456 7890".
func groupedCode(_ code: String) -> String {
    let chars = Array(code)
    let count = chars.count
    guard count > 4 else { return code }
    let groups = (count + 3) / 4
    let size = count / groups
    let longer = count % groups
    var parts: [String] = []
    var at = 0
    for group in 0..<groups {
        let take = size + (group >= groups - longer ? 1 : 0)
        parts.append(String(chars[at..<at + take]))
        at += take
    }
    return parts.joined(separator: " ")
}
