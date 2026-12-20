import SwiftUI
import UIKit
import ImageIO
import KeycoveCore

/// The look, the same choices as on the desktop and Android: an accent colour and what lies behind the
/// screens (colour clouds, a picture that comes with Keycove, or one of the person's own).
///
/// It travels to the vault's other devices through the cloud sync unless `sync` is off: the newest
/// change wins, by `Choice.changedAt`. Each profile has its own (it is its vault's look), kept under its
/// own keys (`Shared.scoped`) and its own pictures; the theme is this device's, for every profile.
@MainActor
final class Look: ObservableObject {
    static let shared = Look()

    /// The choices and their defaults, from the shared core: the same tables the desktop and Android read.
    private nonisolated static let choices = KeycoveCore.lookChoices()

    /// (id kept in the settings, colour), in the order the settings show them.
    nonisolated static let accents: [(id: String, rgb: UInt32)] = choices.accents.map { (id: $0.id, rgb: $0.color.rgb) }

    /// The colour clouds' ids.
    nonisolated static var backdrops: [String] { choices.backdrops }

    /// The pictures that come with Keycove, by id (their files: `lookPhotoFile`).
    nonisolated static var photos: [String] { choices.photos }

    /// The veil a picture always had before it could be set.
    nonisolated static let defaultDim = Int(choices.defaultDim)

    private nonisolated static var customPrefix: String { choices.customPrefix }
    private nonisolated static var maxPicture: UInt64 { choices.maxPicture }

    /// `blur` and `dim`: how much a picture is blurred and darkened, in percent (the desktop's).
    struct Choice: Equatable {
        var accent: String
        var wallpaper: String
        var changedAt: Int64
        var blur: Int = 0
        var dim: Int = Look.defaultDim
        /// Item kinds hidden from the category list and the add menu; nil = never set (the
        /// default: the technical kinds hidden). Synced with the rest of the look.
        var hiddenKinds: [String]? = nil
    }

    @Published private(set) var choice: Choice
    /// Bumped when a picture's bytes change under the same name, so it is drawn again.
    @Published private(set) var pictureVersion = 0

    private var defaults: UserDefaults { Shared.defaults }

    // MARK: Theme

    /// Dark (the default), light, or as the system's: this device's own choice, not synced (as on the desktop).
    static let themes = ["dark", "light", "system"]

    @Published private(set) var theme: String
    /// Whether the system is in its light mode; `SystemSchemeReader` keeps it current.
    @Published private(set) var systemLight: Bool

    /// Whether the light colours are in use.
    var light: Bool { theme == "light" || (theme == "system" && systemLight) }

    /// What the app asks of the system: nil follows it (so `SystemSchemeReader` sees the system's own).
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

    /// The fixed colours and the system's search fields follow; the screens are drawn again (`KeycoveApp`).
    private func themeChanged() {
        guard ThemeFlag.light != light else { return }
        ThemeFlag.light = light
        SearchFieldLook.apply()
    }

    /// The background is one of the person's own pictures (it may be dark: on the light theme its veil starts thicker).
    var isOwnPicture: Bool {
        if case .custom = wallpaper { return true }
        return false
    }

    /// Whether the look goes to (and comes from) the vault's other devices.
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

    /// The key a look setting is kept under for the profile in use (the first profile's are the plain names).
    private nonisolated static func key(_ name: String) -> String { Shared.scoped(name) }

    /// What makes up the look, besides the theme: removed with a profile (`forget`). `look_never_save` is the never-save list
    /// as it was kept before it moved into the vault (`Shared.moveNeverSaveIntoVault`): a profile removed before it was
    /// opened again leaves nothing behind either.
    private nonisolated static let keys = [
        "look_sync", "look_accent", "look_wallpaper", "look_changed_at", "look_blur", "look_dim", "look_hidden", "look_never_save",
    ]

    /// The look of the profile in use, as it was kept.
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

    /// Another profile is in use: its own accent, background and the rest. (The theme stays: it is this device's.)
    func profileChanged() {
        choice = Look.stored()
        imageCache = nil
        lightnessCache = [:]
        // Its picture may have the same name as the last profile's: drawn again either way.
        pictureVersion += 1
    }

    /// Removes the look of a profile being removed (never the one in use). Its pictures go with its folder.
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

    /// Whether the technical kinds are hidden from the category list and the add menu: the settings' one switch, on
    /// when every one of them is hidden (the shared rule). The default (never set) hides them, so most people never
    /// see them.
    var hideTechnical: Bool { KeycoveCore.technicalHidden(hidden: choice.hiddenKinds) }

    /// Whether one kind (`server`, `ssh_key`, …) is left out of the category list and the add menu. A list from another
    /// device may hide only some of the technical kinds, so each is asked about on its own.
    func hidesKind(_ kind: String) -> Bool {
        KeycoveCore.kindHidden(hidden: choice.hiddenKinds, kind: kind)
    }

    /// Hides or shows every technical kind; other entries in the list (from the desktop or a newer app) stay.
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

    /// Blur and darkening of a picture, as a slider moves; `done` when it is let go (then it syncs).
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

    /// The colours that follow the accent, for views to read from the environment (`@Environment(\.look)`),
    /// so a change of accent redraws them.
    var colors: LookColors { LookColors(accentId: choice.accent, light: light) }

    // MARK: Clouds

    struct Cloud {
        /// Centre as a fraction of the screen.
        var x: CGFloat
        var y: CGFloat
        /// Radius as a fraction of the longer side.
        var radius: CGFloat
        var color: Color
        /// Strength at the centre.
        var strength: Double
    }

    /// The clouds of a backdrop for the accent of `colors`, from the shared core (the desktop's and Android's too); none
    /// for "plain".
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

    /// "aurora", "photo:nebula", "custom:background-…jpg", as the desktop keeps it, read by the shared rule: an unknown
    /// id, or a picture name with a folder in it, is the default clouds.
    nonisolated static func wallpaper(of id: String) -> Wallpaper {
        let read = KeycoveCore.lookWallpaper(id: id)
        switch read.kind {
        case "photo": return .photo(read.name)
        case "custom": return .custom(read.name)
        default: return .clouds(read.name)
        }
    }

    var wallpaper: Wallpaper { Look.wallpaper(of: choice.wallpaper) }

    /// A file name with no folder in it, so a setting from elsewhere can't point outside.
    private nonisolated static func plainName(_ name: String) -> Bool {
        KeycoveCore.isPlainFileName(name: name)
    }

    /// The person's own pictures: the first profile's where they always were, another profile's in its own folder (so they
    /// go when it is removed).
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

    /// Writes a picture under its name and keeps only the newest.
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

    /// Takes a picture the person picked and shows it. Returns an error to show, or nil.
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

    /// Where a picture's file is; nil for the clouds.
    func pictureURL(_ wallpaper: Wallpaper) -> URL? {
        switch wallpaper {
        case .photo(let id):
            // Each has a light version for the light theme: a white veil over a dark picture only turns it grey.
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

    /// The picture to draw, scaled down to about `maxSide` pixels. Kept for the next screen's first frame.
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

    /// The picture's mean luminance (0 dark … 1 white), by wallpaper and picture version; measured once on a tiny copy.
    private var lightnessCache: [String: Double] = [:]

    /// How light what lies behind the screens is after its veil, 0 (the dark default) to 1 (a white picture with no
    /// veil). Glass darkens more and text on the backdrop takes a stronger shadow as it rises, so light text stays readable
    /// on a bright picture while the default keeps its see-through look.
    var backdropLight: Double {
        // The light theme has dark text: nothing to make up for.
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
        // The veil is black at dim × 0.84 at the top to dim × 1.16 at the bottom: about dim on the whole.
        let veil = min(Double(choice.dim) / 100, 1)
        return max(0, min(1, picture * (1 - veil)))
    }

    private func measureLightness() -> Double? {
        // Its own tiny copy: the screen's cached picture stays as it is.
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

    /// The look as the shared sync engine reads it, or nil when it doesn't sync. (The engine hashes the picture itself.)
    var syncLook: SyncLook? {
        sync ? current : nil
    }

    /// This device's look as a sync file has it, whether or not it syncs.
    private var current: SyncLook {
        SyncLook(
            accent: choice.accent, wallpaper: choice.wallpaper, changedAt: choice.changedAt, pictureSha256: nil,
            pictureBlur: UInt8(clamping: choice.blur), pictureDim: UInt8(clamping: choice.dim),
            hiddenKinds: choice.hiddenKinds,
            // The never-save list lives in the vault now, synced with the items: the look carries none.
            neverSave: nil
        )
    }

    /// Takes the vault's look from another device, its `changedAt` too, by the shared rule: an accent or background this
    /// build doesn't know becomes the default; without its own picture here (`pictureReady` false) this device's
    /// background stays; blur, dim and the lists stay when the file doesn't carry them.
    func adopt(_ remote: SyncLook, pictureReady: Bool) {
        let taken = KeycoveCore.acceptRemoteLook(remote: remote, current: current, pictureReady: pictureReady)
        store(Choice(
            accent: taken.accent,
            wallpaper: taken.wallpaper,
            changedAt: taken.changedAt,
            blur: taken.pictureBlur.map { Int($0) } ?? choice.blur,
            dim: taken.pictureDim.map { Int($0) } ?? choice.dim,
            // An older device's never-save list in its look goes into the vault (the sync engine does it), not here.
            hiddenKinds: taken.hiddenKinds
        ))
    }

    /// The look here counts as changed at `changedAt`: one chosen before it synced goes up as the newest.
    func markChanged(_ changedAt: Int64) {
        var next = choice
        next.changedAt = changedAt
        store(next)
    }
}

// MARK: - Colours that follow the accent

/// The accent and the colours made from it, as a value in the environment: a view that reads
/// `@Environment(\.look)` redraws when the accent changes.
struct LookColors: Equatable {
    let accentId: String
    /// The light theme: the colours made from the accent are deeper (text) or paler (fills).
    let light: Bool

    static let `default` = LookColors(accentId: "indigo")

    /// The colours, worked out once by the shared core (an unknown accent: the first one's).
    private let palette: LookPalette

    init(accentId: String, light: Bool = false) {
        self.accentId = accentId
        self.light = light
        palette = KeycoveCore.lookPalette(accentId: accentId, light: light)
    }

    var accent: Color { Color(look: palette.accent) }
    var accentEnd: Color { Color(look: palette.accentEnd) }
    /// Light enough to read on the dark theme; dark enough on the light one.
    var accentText: Color { Color(look: palette.accentText) }
    /// The base of the clouds, from the top left: the accent, greyed and dark (pale on the light theme).
    var glow: Color { Color(look: palette.glow) }
    /// A deeper (on the light theme paler) accent for filled areas.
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

    /// A colour of the look as the core worked it out, unrounded (as the app always drew them).
    init(look color: LookColor) {
        self.init(.sRGB, red: color.red, green: color.green, blue: color.blue, opacity: 1)
    }
}
