import Foundation
import Security
import SwiftUI
import UIKit
import WatchConnectivity

/// One authenticator as the iPhone sent it.
struct WatchCode: Codable, Identifiable, Equatable {
    let id: String
    let title: String
    let account: String
    let uri: String
    /// The code's parts as the iPhone's core read them from `uri` (clean base32, `SHA1`/`SHA256`/`SHA512`, digits,
    /// period); an older iPhone build sends the link only.
    var secret: String? = nil
    var algorithm: String? = nil
    var digits: Int? = nil
    var period: Int? = nil
    /// What the iPhone draws for it, sent so the watch draws the same (an older iPhone build sends none): the letter on its
    /// tile (empty: the title has none), the tile's colour `0xRRGGBB`, and how its icon sits in its circle.
    var initial: String? = nil
    var color: UInt32? = nil
    var look: String? = nil

    /// What makes the codes: the parts the iPhone read, else the link, read here.
    var totp: Totp? {
        if let secret, !secret.isEmpty, let algorithm, let digits, let period,
           let parsed = Totp(secret: secret, algorithm: algorithm, digits: digits, period: period) {
            return parsed
        }
        return Totp(uri: uri)
    }
}

/// What the iPhone sends in its application context (`WatchSync` in the app): the codes and the accent.
private struct Payload: Codable {
    var codes: [WatchCode]
    var accent: UInt32?
}

/// The codes from the iPhone, kept in this watch's Keychain so they survive a restart.
@MainActor
final class CodeStore: NSObject, ObservableObject {
    static let shared = CodeStore()

    @Published private(set) var codes: [WatchCode] = []
    @Published private(set) var accent = Color(rgb: 0x7262ff)
    /// Site icons by item id, decoded once.
    @Published private(set) var icons: [String: SiteImage] = [:]

    private override init() {
        super.init()
        if let data = Vault.read() { apply(data, save: false) }
        if let data = Vault.read(Vault.iconsAccount) { applyIcons(data, looks: Vault.read(Vault.looksAccount), save: false) }
        if WCSession.isSupported() {
            WCSession.default.delegate = self
            WCSession.default.activate()
        }
    }

    /// The icons and looks last decoded, so an unchanged set isn't decoded again.
    private var iconData: Data?
    private var lookData: Data?

    /// A context from the iPhone: `["payload": Data, "icons": Data, "looks": Data]` (JSON; the icons are id → PNG in
    /// base64, the looks id → `inset`, `light` or `full`; an older iPhone build sends no looks).
    fileprivate func receive(_ context: [String: Any]) {
        guard let data = context["payload"] as? Data else { return }
        apply(data, save: true)
        if !codes.isEmpty, let icons = context["icons"] as? Data { applyIcons(icons, looks: context["looks"] as? Data, save: true) }
    }

    private func applyIcons(_ data: Data, looks: Data?, save: Bool) {
        guard data != iconData || looks != lookData else { return }
        iconData = data
        lookData = looks
        guard let map = try? JSONDecoder().decode([String: String].self, from: data) else { return }
        let lookOf = looks.flatMap { try? JSONDecoder().decode([String: String].self, from: $0) } ?? [:]
        // Each code carries its icon's look too: the one to go by when the looks don't name it.
        var codeLook: [String: String] = [:]
        for code in codes { if let look = code.look, !look.isEmpty { codeLook[code.id] = look } }
        var decoded: [String: SiteImage] = [:]
        for (id, png) in map {
            if let bytes = Data(base64Encoded: png), let image = SiteImage(data: bytes, look: lookOf[id] ?? codeLook[id]) {
                decoded[id] = image
            }
        }
        icons = decoded
        guard save else { return }
        if map.isEmpty {
            Vault.delete(Vault.iconsAccount)
            Vault.delete(Vault.looksAccount)
        } else {
            Vault.write(data, Vault.iconsAccount)
            if let looks { Vault.write(looks, Vault.looksAccount) } else { Vault.delete(Vault.looksAccount) }
        }
    }

    private func apply(_ data: Data, save: Bool) {
        guard let payload = try? JSONDecoder().decode(Payload.self, from: data) else { return }
        codes = payload.codes
        if let rgb = payload.accent { accent = Color(rgb: rgb) }
        guard save else { return }
        if payload.codes.isEmpty {
            // Turned off on the iPhone, or the vault was removed: nothing of it stays here.
            Vault.delete()
            Vault.delete(Vault.iconsAccount)
            Vault.delete(Vault.looksAccount)
            icons = [:]
            iconData = nil
            lookData = nil
        } else {
            Vault.write(data)
        }
    }
}

extension CodeStore: WCSessionDelegate {
    nonisolated func session(_ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: Error?) {
        let context = session.receivedApplicationContext
        guard !context.isEmpty else { return }
        Task { @MainActor in CodeStore.shared.receive(context) }
    }

    nonisolated func session(_ session: WCSession, didReceiveApplicationContext context: [String: Any]) {
        Task { @MainActor in CodeStore.shared.receive(context) }
    }
}

/// The Keychain items that hold the list and its icons (readable after the first unlock, never leave this watch).
private enum Vault {
    static let codesAccount = "codes"
    static let iconsAccount = "icons"
    static let looksAccount = "looks"

    private static func query(_ account: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "dev.xacnio.keycove.watch",
            kSecAttrAccount as String: account,
        ]
    }

    static func read(_ account: String = codesAccount) -> Data? {
        var search = query(account)
        search[kSecReturnData as String] = true
        search[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: AnyObject?
        guard SecItemCopyMatching(search as CFDictionary, &result) == errSecSuccess else { return nil }
        return result as? Data
    }

    static func write(_ data: Data, _ account: String = codesAccount) {
        let base = query(account)
        let attributes: [String: Any] = [
            kSecValueData as String: data,
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]
        if SecItemUpdate(base as CFDictionary, attributes as CFDictionary) == errSecItemNotFound {
            SecItemAdd(base.merging(attributes) { $1 } as CFDictionary, nil)
        }
    }

    static func delete(_ account: String = codesAccount) {
        SecItemDelete(query(account) as CFDictionary)
    }
}

/// A site icon, decoded once, with how it sits in its circle: as the iPhone's core says (`siteIconLook`, the rule every
/// app uses), else (an older iPhone build) measured here as the phones used to.
struct SiteImage {
    enum Look {
        /// An opaque square: fills the circle.
        case full
        /// A dark see-through logo: on a light grey circle, smaller.
        case light
        /// Anything else: on a dark circle, smaller.
        case inset
    }

    let image: UIImage
    let look: Look

    /// `look`: the iPhone's word for it (`inset`, `light` or `full`), if it sent one.
    init?(data: Data, look key: String?) {
        guard let image = UIImage(data: data), let cg = image.cgImage else { return nil }
        self.image = image
        switch key {
        case "full": look = .full
        case "light": look = .light
        case "inset": look = .inset
        default: look = SiteImage.look(of: cg)
        }
    }

    private static func look(of cg: CGImage) -> Look {
        let side = 48
        var pixels = [UInt8](repeating: 0, count: side * side * 4)
        let drawn = pixels.withUnsafeMutableBytes { buffer -> Bool in
            guard let context = CGContext(
                data: buffer.baseAddress, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side * 4,
                space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            ) else { return false }
            context.draw(cg, in: CGRect(x: 0, y: 0, width: side, height: side))
            return true
        }
        guard drawn else { return .inset }
        var weight = 0.0, luminance = 0.0
        var clear = 0
        for index in 0..<(side * side) {
            let r = Double(pixels[index * 4]) / 255
            let g = Double(pixels[index * 4 + 1]) / 255
            let b = Double(pixels[index * 4 + 2]) / 255
            let a = Double(pixels[index * 4 + 3]) / 255
            if a < 0.5 { clear += 1 }
            // Premultiplied already: the colour is alpha × colour.
            luminance += 0.2126 * r + 0.7152 * g + 0.0722 * b
            weight += a
        }
        func solid(_ x: Int, _ y: Int) -> Bool { pixels[(y * side + x) * 4 + 3] >= 0xF0 }
        let count = side * side
        if cg.width == cg.height, clear * 50 < count, solid(0, 0), solid(side - 1, 0), solid(0, side - 1), solid(side - 1, side - 1) {
            return .full
        }
        let seeThrough = clear * 10 > count
        return (seeThrough && weight > 0 && luminance / weight < 0.32) ? .light : .inset
    }
}

extension Color {
    init(rgb: UInt32) {
        self.init(
            red: Double((rgb >> 16) & 0xff) / 255,
            green: Double((rgb >> 8) & 0xff) / 255,
            blue: Double(rgb & 0xff) / 255
        )
    }
}
