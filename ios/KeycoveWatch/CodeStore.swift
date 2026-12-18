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
        if let data = Vault.read(Vault.iconsAccount) { applyIcons(data, save: false) }
        if WCSession.isSupported() {
            WCSession.default.delegate = self
            WCSession.default.activate()
        }
    }

    /// The icons last decoded, so an unchanged set isn't decoded again.
    private var iconData: Data?

    /// A context from the iPhone: `["payload": Data, "icons": Data]` (JSON; the icons are id → PNG in base64).
    fileprivate func receive(_ context: [String: Any]) {
        guard let data = context["payload"] as? Data else { return }
        apply(data, save: true)
        if !codes.isEmpty, let icons = context["icons"] as? Data { applyIcons(icons, save: true) }
    }

    private func applyIcons(_ data: Data, save: Bool) {
        guard data != iconData else { return }
        iconData = data
        guard let map = try? JSONDecoder().decode([String: String].self, from: data) else { return }
        icons = map.compactMapValues { Data(base64Encoded: $0).flatMap(SiteImage.init(data:)) }
        guard save else { return }
        if map.isEmpty { Vault.delete(Vault.iconsAccount) } else { Vault.write(data, Vault.iconsAccount) }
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
            icons = [:]
            iconData = nil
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

/// A site icon, decoded once, with how it sits in its circle (the phones' rule: HomeRows.swift `look(of:)`,
/// Android's `lookOf`).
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

    init?(data: Data) {
        guard let image = UIImage(data: data), let cg = image.cgImage else { return nil }
        self.image = image
        look = SiteImage.look(of: cg)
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
