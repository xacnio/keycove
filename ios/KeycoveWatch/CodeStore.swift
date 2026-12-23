// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import CryptoKit
import Foundation
import LocalAuthentication
import Security
import SwiftUI
import UIKit
import WatchConnectivity

struct WatchCode: Codable, Identifiable, Equatable {
    let id: String
    let title: String
    let account: String
    let uri: String
    /// Parts parsed by the iPhone's core from `uri` (base32, SHA1/SHA256/SHA512, digits, period).
    /// Older iPhone builds send the link only.
    var secret: String? = nil
    var algorithm: String? = nil
    var digits: Int? = nil
    var period: Int? = nil
    /// Tile letter (empty: none), colour 0xRRGGBB and icon look, as the iPhone draws them.
    /// Older iPhone builds send none.
    var initial: String? = nil
    var color: UInt32? = nil
    var look: String? = nil

    /// The iPhone's parts, else parsed from the link here.
    var totp: Totp? {
        if let secret, !secret.isEmpty, let algorithm, let digits, let period,
           let parsed = Totp(secret: secret, algorithm: algorithm, digits: digits, period: period) {
            return parsed
        }
        return Totp(uri: uri)
    }
}

/// The iPhone's application context (WatchSync in the app).
private struct Payload: Codable {
    var codes: [WatchCode]
    var accent: UInt32?
}

/// Kept in the watch's Keychain so the codes survive a restart. Only behind a watch passcode: without
/// one, whoever finds the watch would read every code.
@MainActor
final class CodeStore: NSObject, ObservableObject {
    static let shared = CodeStore()

    @Published private(set) var codes: [WatchCode] = []
    @Published private(set) var accent = Color(rgb: 0x7262ff)
    @Published private(set) var icons: [String: SiteImage] = [:]
    /// No passcode on the watch: nothing is kept or shown.
    @Published private(set) var needsPasscode = false

    private override init() {
        super.init()
        #if DEBUG
        // Store screenshots: made-up codes; neither the Keychain nor the iPhone is touched.
        if StoreDemo.active {
            codes = StoreDemo.codes
            icons = StoreDemo.icons
            return
        }
        #endif
        load()
        if WCSession.isSupported() {
            WCSession.default.delegate = self
            WCSession.default.activate()
        }
    }

    private func load() {
        needsPasscode = !Vault.passcodeSet
        guard !needsPasscode else {
            // Also what an earlier version kept without one.
            forget()
            Vault.deleteKey()
            return
        }
        guard codes.isEmpty else { return }
        if let data = Vault.read() { apply(data, save: false) }
        if let data = Vault.read(Vault.iconsAccount) { applyIcons(data, looks: Vault.read(Vault.looksAccount), save: false) }
    }

    /// The app is on screen: a passcode may have been set or removed, and what came while the watch was
    /// locked couldn't be read or kept.
    func wake() {
        guard !StoreDemo.active else { return }
        load()
        guard WCSession.isSupported(), WCSession.default.activationState == .activated else { return }
        activated(WCSession.default.receivedApplicationContext)
    }

    fileprivate func activated(_ context: [String: Any]) {
        guard !needsPasscode else { return }
        // The iPhone seals the codes to it. Unreadable while the watch is locked: `wake` sends it.
        if let key = Vault.key()?.publicKey.rawRepresentation, WCSession.default.applicationContext["key"] as? Data != key {
            try? WCSession.default.updateApplicationContext(["key": key])
        }
        if !context.isEmpty { receive(context) }
    }

    private func forget() {
        codes = []
        icons = [:]
        iconData = nil
        lookData = nil
        Vault.delete()
        Vault.delete(Vault.iconsAccount)
        Vault.delete(Vault.looksAccount)
    }

    /// Last decoded data, so an unchanged set isn't decoded again.
    private var iconData: Data?
    private var lookData: Data?

    /// ["sealed": Data] to this watch's key, or as is from older iPhone builds and when there is nothing
    /// to show: ["payload": Data, "icons": Data, "looks": Data], JSON. Icons: id → base64 PNG;
    /// looks: id → inset, light or full (absent from older iPhone builds).
    fileprivate func receive(_ given: [String: Any]) {
        guard Vault.passcodeSet else { return }
        var context = given
        if let sealed = given["sealed"] as? Data {
            guard let key = Vault.key(), let parts = try? WatchSeal.open(sealed, with: key),
                  let opened = try? PropertyListDecoder().decode([String: Data].self, from: parts) else { return }
            context = opened
        }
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
        // Each code also carries its icon's look, used when `looks` doesn't name it.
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
        if let rgb = payload.accent { accent = Color(rgb: rgb) }
        if payload.codes.isEmpty {
            // Off on the iPhone, or the vault was removed: keep nothing here.
            if save { forget() } else { codes = [] }
            return
        }
        // Never only in memory: what can't be kept behind the passcode isn't shown. `wake` tries again.
        guard !save || Vault.write(data) else { return }
        codes = payload.codes
    }
}

extension CodeStore: WCSessionDelegate {
    nonisolated func session(_ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: Error?) {
        let context = session.receivedApplicationContext
        guard state == .activated else { return }
        Task { @MainActor in CodeStore.shared.activated(context) }
    }

    nonisolated func session(_ session: WCSession, didReceiveApplicationContext context: [String: Any]) {
        Task { @MainActor in CodeStore.shared.receive(context) }
    }
}

/// Readable while the watch is unlocked, and gone with its passcode; this device only.
private enum Vault {
    static let codesAccount = "codes"
    static let iconsAccount = "icons"
    static let looksAccount = "looks"
    private static let keyAccount = "key"

    static var passcodeSet: Bool {
        #if targetEnvironment(simulator)
        // The simulator has no passcode.
        return true
        #else
        var problem: NSError?
        if LAContext().canEvaluatePolicy(.deviceOwnerAuthentication, error: &problem) { return true }
        return problem?.code != LAError.passcodeNotSet.rawValue
        #endif
    }

    #if targetEnvironment(simulator)
    private static let access = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
    #else
    private static let access = kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly
    #endif

    /// This watch's own key, made once. nil while the watch is locked or has no passcode.
    static func key() -> Curve25519.KeyAgreement.PrivateKey? {
        let (status, kept) = find(keyAccount)
        if let kept, let key = try? Curve25519.KeyAgreement.PrivateKey(rawRepresentation: kept) {
            // One from an earlier version moves behind the passcode.
            return write(kept, keyAccount) ? key : nil
        }
        // Only when there is none: an unreadable one must not be replaced.
        guard status == errSecItemNotFound || status == errSecSuccess else { return nil }
        let key = Curve25519.KeyAgreement.PrivateKey()
        return write(key.rawRepresentation, keyAccount) ? key : nil
    }

    static func deleteKey() { delete(keyAccount) }

    private static func query(_ account: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "dev.xacnio.keycove.watch",
            kSecAttrAccount as String: account,
        ]
    }

    static func read(_ account: String = codesAccount) -> Data? { find(account).1 }

    private static func find(_ account: String) -> (OSStatus, Data?) {
        var search = query(account)
        search[kSecReturnData as String] = true
        search[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: AnyObject?
        let status = SecItemCopyMatching(search as CFDictionary, &result)
        return (status, status == errSecSuccess ? result as? Data : nil)
    }

    @discardableResult
    static func write(_ data: Data, _ account: String = codesAccount) -> Bool {
        let base = query(account)
        let attributes: [String: Any] = [
            kSecValueData as String: data,
            kSecAttrAccessible as String: access,
        ]
        var status = SecItemUpdate(base as CFDictionary, attributes as CFDictionary)
        if status == errSecItemNotFound { status = SecItemAdd(base.merging(attributes) { $1 } as CFDictionary, nil) }
        return status == errSecSuccess
    }

    static func delete(_ account: String = codesAccount) {
        SecItemDelete(query(account) as CFDictionary)
    }
}

/// Look from the iPhone's core (siteIconLook), else measured here for older iPhone builds.
struct SiteImage {
    enum Look {
        /// Opaque square: fills the circle.
        case full
        /// Dark transparent logo: smaller, on a light grey circle.
        case light
        /// Anything else: smaller, on a dark circle.
        case inset
    }

    let image: UIImage
    let look: Look

    /// `look`: the iPhone's inset, light or full, if sent.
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
