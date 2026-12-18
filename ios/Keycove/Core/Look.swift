import SwiftUI
import UIKit
import ImageIO
import CryptoKit
import KeycoveCore

/// The look, the same choices as on the desktop and Android: an accent colour and what lies behind the
/// screens (colour clouds, a picture that comes with Keycove, or one of the person's own).
///
/// It travels to the vault's other devices through the cloud sync unless `sync` is off: the newest
/// change wins, by `Choice.changedAt`.
@MainActor
final class Look: ObservableObject {
    static let shared = Look()

    /// (id kept in the settings, colour): the desktop's `theme::ACCENTS`, in the same order.
    nonisolated static let accents: [(id: String, rgb: UInt32)] = [
        ("indigo", 0x7262ff), ("blue", 0x3b82f6), ("cyan", 0x06b6d4), ("green", 0x22c55e),
        ("amber", 0xf59e0b), ("orange", 0xf97316), ("pink", 0xec4899), ("red", 0xef4444),
    ]

    /// The colour clouds: the desktop's `theme::Backdrop`.
    nonisolated static let backdrops = ["violet", "aurora", "ocean", "sunset", "forest", "plain"]

    /// The pictures that come with Keycove (`backgrounds/<id>.jpg`): `theme::PHOTOS`.
    nonisolated static let photos = ["nebula", "ocean", "dusk", "aurora"]

    /// The veil a picture always had before it could be set.
    nonisolated static let defaultDim = 50

    private nonisolated static let customPrefix = "background-"
    private nonisolated static let maxPicture = 25 * 1024 * 1024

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

    /// Whether the look goes to (and comes from) the vault's other devices.
    var sync: Bool {
        get { defaults.object(forKey: "look_sync") as? Bool ?? true }
        set {
            defaults.set(newValue, forKey: "look_sync")
            objectWillChange.send()
            if newValue { CloudSync.shared.soon() }
        }
    }

    private init() {
        let d = Shared.defaults
        choice = Choice(
            accent: d.string(forKey: "look_accent") ?? "indigo",
            wallpaper: d.string(forKey: "look_wallpaper") ?? "violet",
            changedAt: Int64(d.object(forKey: "look_changed_at") as? Int ?? 0),
            blur: d.object(forKey: "look_blur") as? Int ?? 0,
            dim: d.object(forKey: "look_dim") as? Int ?? Look.defaultDim,
            hiddenKinds: d.object(forKey: "look_hidden") as? [String]
        )
    }

    private func store(_ next: Choice) {
        choice = next
        defaults.set(next.accent, forKey: "look_accent")
        defaults.set(next.wallpaper, forKey: "look_wallpaper")
        defaults.set(Int(next.changedAt), forKey: "look_changed_at")
        defaults.set(next.blur, forKey: "look_blur")
        defaults.set(next.dim, forKey: "look_dim")
        if let hidden = next.hiddenKinds {
            defaults.set(hidden, forKey: "look_hidden")
        } else {
            defaults.removeObject(forKey: "look_hidden")
        }
    }

    private nonisolated static func now() -> Int64 { Int64(Date().timeIntervalSince1970 * 1000) }

    /// The technical kinds' ids (server, ssh_key, …), from the shared catalog.
    nonisolated static var technicalIds: [String] { KeycoveCore.kinds().filter { $0.technical }.map { $0.kind } }

    /// Whether the technical kinds are hidden from the category list and the add menu. The default
    /// (never set) hides them, so most people never see them.
    var hideTechnical: Bool { !(choice.hiddenKinds ?? Look.technicalIds).isEmpty }

    func setHideTechnical(_ on: Bool) {
        let next = on ? Look.technicalIds : []
        guard next != (choice.hiddenKinds ?? Look.technicalIds) else { return }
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
    var colors: LookColors { LookColors(accentId: choice.accent) }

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

    /// The clouds of a backdrop: the desktop's `Backdrop::clouds`, with its radii in pixels over a window
    /// about 1100 pixels wide.
    nonisolated static func clouds(_ backdrop: String, colors c: LookColors) -> [Cloud] {
        func cloud(_ x: CGFloat, _ y: CGFloat, _ radius: CGFloat, _ color: Color, _ strength: Double) -> Cloud {
            Cloud(x: x, y: y, radius: radius / 1100, color: color, strength: strength)
        }
        func hex(_ rgb: UInt32) -> Color { Color(rgb: rgb) }
        switch backdrop {
        case "ocean":
            return [
                cloud(0.2, 0, 520, hex(0x2563eb), 0.40), cloud(0.75, 0.3, 440, hex(0x06b6d4), 0.24),
                cloud(0.98, 1, 560, hex(0x14b8a6), 0.22), cloud(0, 0.9, 420, hex(0x3b82f6), 0.22),
            ]
        case "sunset":
            return [
                cloud(0.2, 0, 520, hex(0xf97316), 0.30), cloud(0.75, 0.25, 440, hex(0xec4899), 0.28),
                cloud(0.98, 1, 560, hex(0xa855f7), 0.26), cloud(0, 0.9, 420, hex(0xf43f5e), 0.18),
            ]
        case "forest":
            return [
                cloud(0.2, 0, 520, hex(0x10b981), 0.32), cloud(0.75, 0.3, 440, hex(0x84cc16), 0.16),
                cloud(0.98, 1, 560, hex(0x0ea5e9), 0.20), cloud(0, 0.9, 420, hex(0x22c55e), 0.18),
            ]
        case "plain":
            return []
        case "violet":
            // The default: the accent and its violet end only, as the app icon has them.
            return [
                cloud(0.2, 0, 540, c.accent, 0.40), cloud(0.85, 0.12, 460, c.accentEnd, 0.30),
                cloud(0.95, 1, 520, c.shifted(hue: 0.04, saturation: 0) { $0 * 0.8 }, 0.16),
                cloud(0, 0.92, 420, c.shifted(hue: -0.06, saturation: 0) { $0 * 0.85 }, 0.20),
            ]
        default:
            return [
                cloud(0.22, 0, 520, c.accent, 0.42), cloud(0.72, 0.28, 420, c.accentEnd, 0.22),
                cloud(0.98, 1, 560, hex(0x22c6e8), 0.18), cloud(0, 0.9, 420, c.shifted(hue: -0.08, saturation: 0) { $0 }, 0.22),
            ]
        }
    }

    // MARK: Wallpaper

    enum Wallpaper: Equatable {
        case clouds(String)
        case photo(String)
        case custom(String)
    }

    /// "aurora", "photo:nebula", "custom:background-…jpg", as the desktop keeps it.
    nonisolated static func wallpaper(of id: String) -> Wallpaper {
        if id.hasPrefix("photo:") {
            let name = String(id.dropFirst("photo:".count))
            if photos.contains(name) { return .photo(name) }
        }
        if id.hasPrefix("custom:") {
            let name = String(id.dropFirst("custom:".count))
            if plainName(name) { return .custom(name) }
        }
        return .clouds(backdrops.contains(id) ? id : "violet")
    }

    var wallpaper: Wallpaper { Look.wallpaper(of: choice.wallpaper) }

    /// A file name with no folder in it, so a setting from elsewhere can't point outside.
    private nonisolated static func plainName(_ name: String) -> Bool {
        !name.isEmpty && name != "." && name != ".." && !name.contains(where: { $0 == "/" || $0 == "\\" || $0 == ":" })
    }

    private var folder: URL {
        let url = Shared.container.appendingPathComponent("backgrounds", isDirectory: true)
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
        if bytes.count > Look.maxPicture { return L("picture_too_large") }
        guard let ext = Look.extensionOf(bytes) else { return L("picture_unknown") }
        guard UIImage(data: bytes) != nil else { return L("picture_unreadable") }
        let name = "\(Look.customPrefix)\(Look.now()).\(ext)"
        guard savePicture(name: name, bytes: bytes) else { return L("picture_unreadable") }
        setWallpaper("custom:\(name)")
        return nil
    }

    private nonisolated static func extensionOf(_ bytes: Data) -> String? {
        func starts(_ magic: [UInt8]) -> Bool { bytes.count >= magic.count && Array(bytes.prefix(magic.count)) == magic }
        if starts([0x89, 0x50, 0x4E, 0x47]) { return "png" }
        if starts([0xFF, 0xD8, 0xFF]) { return "jpg" }
        if starts([0x52, 0x49, 0x46, 0x46]), bytes.count > 12, String(data: bytes[8..<12], encoding: .ascii) == "WEBP" { return "webp" }
        if starts([0x42, 0x4D]) { return "bmp" }
        if starts([0x47, 0x49, 0x46, 0x38]) { return "gif" }
        if starts([0x00, 0x00, 0x00]), bytes.count > 12, String(data: bytes[4..<12], encoding: .ascii)?.hasPrefix("ftyphei") == true { return "heic" }
        return nil
    }

    private var imageCache: (wallpaper: Wallpaper, side: Int, image: UIImage)?

    /// Where a picture's file is; nil for the clouds.
    func pictureURL(_ wallpaper: Wallpaper) -> URL? {
        switch wallpaper {
        case .photo(let id):
            return Bundle.main.url(forResource: id, withExtension: "jpg", subdirectory: "backgrounds")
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
        if let cache = imageCache, cache.wallpaper == wallpaper, cache.side == maxSide { return cache.image }
        guard let data = pictureData(wallpaper), let image = Look.downscaled(data, maxSide: maxSide) else { return nil }
        imageCache = (wallpaper, maxSide, image)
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

    nonisolated static func sha256(_ bytes: Data) -> String {
        SHA256.hash(data: bytes).map { String(format: "%02x", $0) }.joined()
    }

    // MARK: Sync

    /// The look as the shared sync engine reads it, or nil when it doesn't sync. (The engine hashes the picture itself.)
    var syncLook: SyncLook? {
        guard sync else { return nil }
        return SyncLook(
            accent: choice.accent, wallpaper: choice.wallpaper, changedAt: choice.changedAt, pictureSha256: nil,
            pictureBlur: UInt8(clamping: choice.blur), pictureDim: UInt8(clamping: choice.dim),
            hiddenKinds: choice.hiddenKinds
        )
    }

    /// Takes the vault's look from another device, its `changedAt` too. Without its picture here (`pictureReady` false) this
    /// device's background stays; blur and dim stay when the file doesn't carry them.
    func adopt(_ remote: SyncLook, pictureReady: Bool) {
        store(Choice(
            accent: remote.accent,
            wallpaper: pictureReady ? remote.wallpaper : choice.wallpaper,
            changedAt: remote.changedAt,
            blur: remote.pictureBlur.map { min(Int($0), 100) } ?? choice.blur,
            dim: remote.pictureDim.map { min(Int($0), 100) } ?? choice.dim,
            hiddenKinds: remote.hiddenKinds ?? choice.hiddenKinds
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
    var accentId: String

    static let `default` = LookColors(accentId: "indigo")

    private var rgb: UInt32 {
        (Look.accents.first { $0.id == accentId } ?? Look.accents[0]).rgb
    }

    private var hsl: HSL { HSL(rgb: rgb) }

    /// The accent moved in hue, saturation and lightness, like the desktop's `shifted`.
    func shifted(hue: Double, saturation: Double, _ lightness: (Double) -> Double) -> Color {
        var value = hsl
        value.h = (value.h + hue * 360).truncatingRemainder(dividingBy: 360)
        if value.h < 0 { value.h += 360 }
        value.s = min(max(value.s + saturation, 0), 1)
        value.l = min(max(lightness(value.l), 0), 1)
        return value.color
    }

    var accent: Color { Color(rgb: rgb) }
    var accentEnd: Color { shifted(hue: 0.07, saturation: 0) { $0 } }
    var accentText: Color { shifted(hue: 0, saturation: 0) { max($0, 0.8) } }
    /// The base of the clouds, from the top left: the accent, greyed and dark.
    var glow: Color { shifted(hue: 0, saturation: -0.4) { _ in 0.12 } }
    /// A darker accent for filled areas.
    var container: Color { shifted(hue: 0, saturation: -0.25) { _ in 0.2 } }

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
}
