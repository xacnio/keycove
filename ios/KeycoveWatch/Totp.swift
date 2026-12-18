import Foundation
import CryptoKit

/// A time-based one-time code (RFC 6238), made from the `otpauth://totp/...` link the iPhone sends.
/// The watch computes its codes itself; the vault never runs here.
struct Totp {
    enum Algorithm { case sha1, sha256, sha512 }

    let secret: Data
    let algorithm: Algorithm
    let digits: Int
    let period: Int

    /// Parses `otpauth://totp/Label?secret=...&algorithm=...&digits=...&period=...`; nil when it isn't one.
    init?(uri: String) {
        guard let components = URLComponents(string: uri.trimmingCharacters(in: .whitespaces)),
              components.scheme?.lowercased() == "otpauth",
              components.host?.lowercased() == "totp" else { return nil }
        var query: [String: String] = [:]
        for item in components.queryItems ?? [] {
            if let value = item.value { query[item.name.lowercased()] = value }
        }
        guard let encoded = query["secret"], let secret = Totp.base32(encoded), !secret.isEmpty else { return nil }
        switch query["algorithm"]?.uppercased() {
        case "SHA256": algorithm = .sha256
        case "SHA512": algorithm = .sha512
        default: algorithm = .sha1
        }
        let digits = query["digits"].flatMap(Int.init) ?? 6
        let period = query["period"].flatMap(Int.init) ?? 30
        guard (4...10).contains(digits), period > 0 else { return nil }
        self.secret = secret
        self.digits = digits
        self.period = period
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

/// "123456" → "123 456", "12345678" → "1234 5678": two halves, as the phone shows them.
func groupedCode(_ code: String) -> String {
    guard code.count >= 6 else { return code }
    let middle = code.index(code.startIndex, offsetBy: code.count / 2)
    return code[..<middle] + " " + code[middle...]
}
