// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import UIKit
import ImageIO
import KeycoveCore

/// Accent and backdrop, shared with desktop and Android. Per profile; syncs unless `sync` is off,
/// newest `changedAt` wins. The theme is per device.
@MainActor
final class Look: ObservableObject {
    static let shared = Look()

    private nonisolated static let choices = KeycoveCore.lookChoices()

    nonisolated static let accents: [(id: String, rgb: UInt32)] = choices.accents.map { (id: $0.id, rgb: $0.color.rgb) }

    nonisolated static var backdrops: [String] { choices.backdrops }

    nonisolated static var photos: [String] { choices.photos }

    /// Default veil, in percent.
    nonisolated static let defaultDim = Int(choices.defaultDim)

    private nonisolated static var customPrefix: String { choices.customPrefix }
    private nonisolated static var maxPicture: UInt64 { choices.maxPicture }

    /// `blur` and `dim` are percentages, as on the desktop.
    struct Choice: Equatable {
        var accent: String
        var wallpaper: String
        var changedAt: Int64
        var blur: Int = 0
        var dim: Int = Look.defaultDim
        /// nil = never set (technical kinds hidden by default). Synced with the look.
        var hiddenKinds: [String]? = nil
    }

    @Published private(set) var choice: Choice
    /// Bumped when a picture's bytes change under the same name.
    @Published private(set) var pictureVersion = 0

    private var defaults: UserDefaults { Shared.defaults }

    // MARK: Theme

    static let themes = ["dark", "light", "system"]

    @Published private(set) var theme: String
    @Published private(set) var systemLight: Bool

    var light: Bool { theme == "light" || (theme == "system" && systemLight) }

    /// nil follows the system, so `SystemSchemeReader` sees its real scheme.
    var preferredScheme: ColorScheme? {
        switch theme {
        case "light": return .light
        case "system": return nil
        default: return .dark
        }
    }

    func chooseTheme(_ id: String) {
        guard Look.themes.contains(id), id != theme else { return }
        theme = id
        defaults.set(id, forKey: "look_theme")
        themeChanged()
    }

    func setSystemLight(_ value: Bool) {
        guard value != systemLight else { return }
        systemLight = value
        themeChanged()
    }

    private func themeChanged() {
        guard ThemeFlag.light != light else { return }
        ThemeFlag.light = light
        SearchFieldLook.apply()
    }

    /// Own pictures may be dark, so the light theme starts with a thicker veil.
    var isOwnPicture: Bool {
        if case .custom = wallpaper { return true }
        return false
    }

    var sync: Bool {
        get { defaults.object(forKey: Look.key("look_sync")) as? Bool ?? true }
        set {
            defaults.set(newValue, forKey: Look.key("look_sync"))
            objectWillChange.send()
            if newValue { CloudSync.shared.soon() }
        }
    }

    private init() {
        choice = Look.stored()
        theme = Shared.defaults.string(forKey: "look_theme").flatMap { Look.themes.contains($0) ? $0 : nil } ?? "dark"
        systemLight = UIScreen.main.traitCollection.userInterfaceStyle == .light
        ThemeFlag.light = light
    }

    private nonisolated static func key(_ name: String) -> String { Shared.scoped(name) }

    /// Removed with a profile. `look_never_save` is the legacy pre-vault never-save list
    /// (`Shared.moveNeverSaveIntoVault`), dropped too for profiles never reopened.
    private nonisolated static let keys = [
        "look_sync", "look_accent", "look_wallpaper", "look_changed_at", "look_blur", "look_dim", "look_hidden", "look_never_save",
    ]

    private static func stored() -> Choice {
        let d = Shared.defaults
        return Choice(
            accent: d.string(forKey: key("look_accent")) ?? choices.defaultAccent,
            wallpaper: d.string(forKey: key("look_wallpaper")) ?? choices.defaultBackdrop,
            changedAt: Int64(d.object(forKey: key("look_changed_at")) as? Int ?? 0),
            blur: d.object(forKey: key("look_blur")) as? Int ?? 0,
            dim: d.object(forKey: key("look_dim")) as? Int ?? Look.defaultDim,
            hiddenKinds: d.object(forKey: key("look_hidden")) as? [String]
        )
    }

    func profileChanged() {
        choice = Look.stored()
        imageCache = nil
        lightnessCache = [:]
        // The new picture may share the old one's name.
        pictureVersion += 1
    }

    nonisolated static func forget(profile id: String) {
        for name in keys {
            Shared.defaults.removeObject(forKey: Shared.scoped(name, profile: id))
        }
    }

    private func store(_ next: Choice) {
        choice = next
        defaults.set(next.accent, forKey: Look.key("look_accent"))
        defaults.set(next.wallpaper, forKey: Look.key("look_wallpaper"))
        defaults.set(Int(next.changedAt), forKey: Look.key("look_changed_at"))
        defaults.set(next.blur, forKey: Look.key("look_blur"))
        defaults.set(next.dim, forKey: Look.key("look_dim"))
        if let hidden = next.hiddenKinds {
            defaults.set(hidden, forKey: Look.key("look_hidden"))
        } else {
            defaults.removeObject(forKey: Look.key("look_hidden"))
        }
    }

    private nonisolated static func now() -> Int64 { Int64(Date().timeIntervalSince1970 * 1000) }

    var hideTechnical: Bool { KeycoveCore.technicalHidden(hidden: choice.hiddenKinds) }

    /// Another device may hide only some technical kinds, so each is checked on its own.
    func hidesKind(_ kind: String) -> Bool {
        KeycoveCore.kindHidden(hidden: choice.hiddenKinds, kind: kind)
    }

    /// Other entries in the list (desktop or newer app) stay.
    func setHideTechnical(_ on: Bool) {
        let next = KeycoveCore.setTechnicalHidden(hidden: choice.hiddenKinds, hide: on)
        guard next != (choice.hiddenKinds ?? KeycoveCore.defaultHiddenKinds()) else { return }
        var updated = choice
        updated.hiddenKinds = next
        updated.changedAt = Look.now()
        store(updated)
        CloudSync.shared.soon()
    }

    func setAccent(_ id: String) {
        guard id != choice.accent else { return }
        var next = choice
        next.accent = id
        next.changedAt = Look.now()
        store(next)
        CloudSync.shared.soon()
    }

    func setWallpaper(_ id: String) {
        guard id != choice.wallpaper else { return }
        var next = choice
        next.wallpaper = id
        next.changedAt = Look.now()
        store(next)
        CloudSync.shared.soon()
    }

    func setPictureLook(blur: Int, dim: Int, done: Bool) {
        var next = choice
        next.blur = min(max(blur, 0), 100)
        next.dim = min(max(dim, 0), 100)
        if next != choice {
            next.changedAt = Look.now()
            store(next)
        }
        if done { CloudSync.shared.soon() }
    }

    // MARK: Colours

    /// Read via `@Environment(\.look)` so accent changes redraw.
    var colors: LookColors { LookColors(accentId: choice.accent, light: light) }

    // MARK: Clouds

    struct Cloud {
        /// Fraction of the screen.
        var x: CGFloat
        var y: CGFloat
        /// Fraction of the longer side.
        var radius: CGFloat
        var color: Color
        var strength: Double
    }

    nonisolated static func clouds(_ backdrop: String, colors: LookColors) -> [Cloud] {
        KeycoveCore.lookClouds(backdrop: backdrop, accentId: colors.accentId).map { cloud in
            Cloud(x: CGFloat(cloud.x), y: CGFloat(cloud.y), radius: CGFloat(cloud.radius), color: Color(look: cloud.color), strength: cloud.strength)
        }
    }

    // MARK: Wallpaper

    enum Wallpaper: Equatable {
        case clouds(String)
        case photo(String)
        case custom(String)
    }

    /// e.g. "aurora", "photo:nebula", "custom:background-…jpg". Unknown ids or names
    /// with a folder fall back to the default clouds.
    nonisolated static func wallpaper(of id: String) -> Wallpaper {
        let read = KeycoveCore.lookWallpaper(id: id)
        switch read.kind {
        case "photo": return .photo(read.name)
        case "custom": return .custom(read.name)
        default: return .clouds(read.name)
        }
    }

    var wallpaper: Wallpaper { Look.wallpaper(of: choice.wallpaper) }

    /// Rejects folders so a synced setting can't point outside.
    private nonisolated static func plainName(_ name: String) -> Bool {
        KeycoveCore.isPlainFileName(name: name)
    }

    /// First profile's pictures stay where they always were; others use a per-profile folder.
    private var folder: URL {
        let base = Shared.profileId == Shared.firstProfile
            ? Shared.container
            : URL(fileURLWithPath: Shared.profile.folder, isDirectory: true)
        let url = base.appendingPathComponent("backgrounds", isDirectory: true)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    func pictureFile(_ name: String) -> URL? {
        Look.plainName(name) ? folder.appendingPathComponent(name) : nil
    }

    @discardableResult
    func savePicture(name: String, bytes: Data) -> Bool {
        guard let file = pictureFile(name) else { return false }
        do {
            try bytes.write(to: file, options: .atomic)
            let others = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
            for other in others where other.lastPathComponent.hasPrefix(Look.customPrefix) && other.lastPathComponent != name {
                try? FileManager.default.removeItem(at: other)
            }
            imageCache = nil
            pictureVersion += 1
            return true
        } catch {
            return false
        }
    }

    func choosePicture(_ bytes: Data) -> String? {
        if UInt64(bytes.count) > Look.maxPicture { return L("picture_too_large") }
        guard let ext = KeycoveCore.pictureExtension(head: Data(bytes.prefix(64))) else { return L("picture_unknown") }
        guard UIImage(data: bytes) != nil else { return L("picture_unreadable") }
        let name = "\(Look.customPrefix)\(Look.now()).\(ext)"
        guard savePicture(name: name, bytes: bytes) else { return L("picture_unreadable") }
        setWallpaper("custom:\(name)")
        return nil
    }

    private var imageCache: (wallpaper: Wallpaper, light: Bool, side: Int, image: UIImage)?

    func pictureURL(_ wallpaper: Wallpaper) -> URL? {
        switch wallpaper {
        case .photo(let id):
            // Light variants: a white veil over a dark picture only turns it grey.
            return Bundle.main.url(forResource: KeycoveCore.lookPhotoFile(id: id, light: light), withExtension: nil, subdirectory: "backgrounds")
        case .custom(let name):
            return pictureFile(name)
        case .clouds:
            return nil
        }
    }

    private func pictureData(_ wallpaper: Wallpaper) -> Data? {
        pictureURL(wallpaper).flatMap { try? Data(contentsOf: $0) }
    }

    func image(for wallpaper: Wallpaper, maxSide: Int) -> UIImage? {
        if let cache = imageCache, cache.wallpaper == wallpaper, cache.light == light, cache.side == maxSide { return cache.image }
        guard let data = pictureData(wallpaper), let image = Look.downscaled(data, maxSide: maxSide) else { return nil }
        imageCache = (wallpaper, light, maxSide, image)
        return image
    }

    nonisolated static func downscaled(_ data: Data, maxSide: Int) -> UIImage? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: maxSide,
        ]
        return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary).map { UIImage(cgImage: $0) }
    }

    // MARK: How light the backdrop is

    private var lightnessCache: [String: Double] = [:]

    /// Backdrop lightness after its veil, 0 (dark default) to 1 (white, no veil).
    /// Glass darkens and text shadows strengthen as it rises.
    var backdropLight: Double {
        if light { return 0 }
        let picture: Double
        switch wallpaper {
        case .clouds:
            return 0
        case .photo, .custom:
            let key = "\(choice.wallpaper)#\(pictureVersion)"
            if let known = lightnessCache[key] {
                picture = known
            } else {
                picture = measureLightness() ?? 0
                lightnessCache[key] = picture
            }
        }
        // Veil is black from dim × 0.84 (top) to dim × 1.16 (bottom): about dim on average.
        let veil = min(Double(choice.dim) / 100, 1)
        return max(0, min(1, picture * (1 - veil)))
    }

    private func measureLightness() -> Double? {
        guard let data = pictureData(wallpaper), let image = Look.downscaled(data, maxSide: 64)?.cgImage else { return nil }
        let side = 16
        var pixels = [UInt8](repeating: 0, count: side * side * 4)
        let drawn = pixels.withUnsafeMutableBytes { buffer -> Bool in
            guard let context = CGContext(
                data: buffer.baseAddress, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side * 4,
                space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
            ) else { return false }
            context.interpolationQuality = .medium
            context.draw(image, in: CGRect(x: 0, y: 0, width: side, height: side))
            return true
        }
        guard drawn else { return nil }
        var total = 0.0
        for index in 0..<(side * side) {
            let r = Double(pixels[index * 4]) / 255
            let g = Double(pixels[index * 4 + 1]) / 255
            let b = Double(pixels[index * 4 + 2]) / 255
            total += 0.2126 * r + 0.7152 * g + 0.0722 * b
        }
        return total / Double(side * side)
    }

    // MARK: Sync

    /// nil when not syncing. The engine hashes the picture itself.
    var syncLook: SyncLook? {
        sync ? current : nil
    }

    private var current: SyncLook {
        SyncLook(
            accent: choice.accent, wallpaper: choice.wallpaper, changedAt: choice.changedAt, pictureSha256: nil,
            pictureBlur: UInt8(clamping: choice.blur), pictureDim: UInt8(clamping: choice.dim),
            hiddenKinds: choice.hiddenKinds,
            neverSave: nil
        )
    }

    /// Unknown accents or backgrounds become defaults; without its picture here the background stays;
    /// blur, dim and lists stay when the file lacks them.
    func adopt(_ remote: SyncLook, pictureReady: Bool) {
        let taken = KeycoveCore.acceptRemoteLook(remote: remote, current: current, pictureReady: pictureReady)
        store(Choice(
            accent: taken.accent,
            wallpaper: taken.wallpaper,
            changedAt: taken.changedAt,
            blur: taken.pictureBlur.map { Int($0) } ?? choice.blur,
            dim: taken.pictureDim.map { Int($0) } ?? choice.dim,
            // Legacy never-save lists in a look are moved into the vault by the sync engine.
            hiddenKinds: taken.hiddenKinds
        ))
    }

    /// Lets a look chosen before syncing go up as the newest.
    func markChanged(_ changedAt: Int64) {
        var next = choice
        next.changedAt = changedAt
        store(next)
    }
}

// MARK: - Colours that follow the accent

struct LookColors: Equatable {
    let accentId: String
    /// Light theme: deeper text, paler fills.
    let light: Bool

    static let `default` = LookColors(accentId: "indigo")

    private let palette: LookPalette

    init(accentId: String, light: Bool = false) {
        self.accentId = accentId
        self.light = light
        palette = KeycoveCore.lookPalette(accentId: accentId, light: light)
    }

    var accent: Color { Color(look: palette.accent) }
    var accentEnd: Color { Color(look: palette.accentEnd) }
    var accentText: Color { Color(look: palette.accentText) }
    var glow: Color { Color(look: palette.glow) }
    var container: Color { Color(look: palette.container) }

    var gradient: LinearGradient {
        LinearGradient(colors: [accent, accentEnd], startPoint: .topLeading, endPoint: .bottomTrailing)
    }
}

private struct LookKey: EnvironmentKey {
    static let defaultValue = LookColors.default
}

extension EnvironmentValues {
    var look: LookColors {
        get { self[LookKey.self] }
        set { self[LookKey.self] = newValue }
    }
}

struct HSL {
    /// Degrees, 0–360.
    var h: Double
    var s: Double
    var l: Double

    init(h: Double, s: Double, l: Double) {
        self.h = h
        self.s = s
        self.l = l
    }

    init(rgb: UInt32) {
        let r = Double((rgb >> 16) & 0xFF) / 255
        let g = Double((rgb >> 8) & 0xFF) / 255
        let b = Double(rgb & 0xFF) / 255
        let high = max(r, g, b), low = min(r, g, b)
        l = (high + low) / 2
        let delta = high - low
        if delta == 0 {
            h = 0
            s = 0
        } else {
            s = delta / (1 - abs(2 * l - 1))
            switch high {
            case r: h = 60 * ((g - b) / delta).truncatingRemainder(dividingBy: 6)
            case g: h = 60 * ((b - r) / delta + 2)
            default: h = 60 * ((r - g) / delta + 4)
            }
            if h < 0 { h += 360 }
        }
    }

    var color: Color {
        let c = (1 - abs(2 * l - 1)) * s
        let x = c * (1 - abs((h / 60).truncatingRemainder(dividingBy: 2) - 1))
        let m = l - c / 2
        let parts: (Double, Double, Double)
        switch h {
        case ..<60: parts = (c, x, 0)
        case ..<120: parts = (x, c, 0)
        case ..<180: parts = (0, c, x)
        case ..<240: parts = (0, x, c)
        case ..<300: parts = (x, 0, c)
        default: parts = (c, 0, x)
        }
        let (r, g, b) = parts
        return Color(.sRGB, red: r + m, green: g + m, blue: b + m, opacity: 1)
    }
}

extension Color {
    /// 0xRRGGBB.
    init(rgb: UInt32, opacity: Double = 1) {
        self.init(.sRGB, red: Double((rgb >> 16) & 0xFF) / 255, green: Double((rgb >> 8) & 0xFF) / 255,
                  blue: Double(rgb & 0xFF) / 255, opacity: opacity)
    }

    init(look color: LookColor) {
        self.init(.sRGB, red: color.red, green: color.green, blue: color.blue, opacity: 1)
    }
}
