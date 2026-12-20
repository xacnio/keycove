import SwiftUI
import ImageIO
import KeycoveCore

/// Theme, accent colour, app icon, background and whether the look follows the vault to other devices.
/// (Android's `LookSettings.kt`; the desktop has the same choices.)
struct AppearanceSettingsPage: View {
    @ObservedObject private var lookModel = Look.shared
    @Environment(\.look) private var colors
    @State private var icon: AppIcons.Icon?
    /// A site's logins under one row in the lists (`HomeSiteGrouping`).
    @AppStorage(HomeSiteGrouping.key, store: Shared.defaults) private var groupSites = true
    /// Kinds with no items out of the category grid (`HomeEmptyKinds`).
    @AppStorage(HomeEmptyKinds.key, store: Shared.defaults) private var hideEmptyKinds = true

    var body: some View {
        PrefPage(title: L("section_appearance")) {
            PrefIntro(L("settings_appearance_intro"))

            VStack(alignment: .leading, spacing: 6) {
                SectionLabel(L("theme"))
                themePanel
            }

            VStack(alignment: .leading, spacing: 6) {
                SectionLabel(L("accent_colour"))
                accentPanel
            }

            VStack(alignment: .leading, spacing: 6) {
                SectionLabel(L("app_icon"))
                iconPanel
            }

            VStack(alignment: .leading, spacing: 6) {
                SectionLabel(L("background"))
                backgroundPanel
            }

            // How the lists show items: this device's choice, not synced with the look.
            VStack(alignment: .leading, spacing: 6) {
                SectionLabel(L("home_items"))
                Panel {
                    PrefSwitchRow(
                        title: L("list_group_sites"),
                        symbol: "rectangle.stack",
                        tint: PrefHue.appearance,
                        isOn: $groupSites
                    )
                    PrefDivider()
                    PrefSwitchRow(
                        title: L("settings_hide_empty_kinds"),
                        subtitle: L("settings_hide_empty_kinds_text"),
                        symbol: "square.grid.2x2",
                        tint: PrefHue.appearance,
                        isOn: $hideEmptyKinds
                    )
                }
            }

            VStack(alignment: .leading, spacing: 6) {
                SectionLabel(L("settings_other_devices"))
                Panel {
                    PrefSwitchRow(
                        title: L("look_sync"),
                        subtitle: L("look_sync_text"),
                        symbol: "iphone.and.arrow.forward",
                        tint: PrefHue.sync,
                        isOn: Binding(get: { lookModel.sync }, set: { lookModel.sync = $0 })
                    )
                }
            }
            // "Hide technical items" is under Protected and technical, as on the desktop.
        }
        .onAppear { icon = AppIcons.current() }
    }

    // MARK: Theme

    /// Dark (the default), light, or as the system: three choices side by side.
    private var themePanel: some View {
        Panel {
            HStack(spacing: 8) {
                ForEach(Look.themes, id: \.self) { id in
                    let selected = lookModel.theme == id
                    Button {
                        lookModel.chooseTheme(id)
                    } label: {
                        VStack(spacing: 6) {
                            Image(systemName: id == "light" ? "sun.max" : id == "system" ? "circle.lefthalf.filled" : "moon")
                                .font(.system(size: 20, weight: .medium))
                                .foregroundStyle(selected ? colors.accentText : Palette.dim)
                            Text(L(id == "light" ? "theme_light" : id == "system" ? "theme_system" : "theme_dark"))
                                .font(.kcLabel)
                                .foregroundStyle(selected ? Palette.text : Palette.dim)
                                .lineLimit(1)
                        }
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 14)
                        .background(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .fill(selected ? colors.accent.opacity(0.16) : Palette.ink(0.04))
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .strokeBorder(selected ? colors.accent : Palette.line, lineWidth: 1)
                        )
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(selected ? .isSelected : [])
                }
            }
            .padding(12)
        }
    }

    // MARK: Accent

    private var accentPanel: some View {
        Panel {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 64), spacing: 8)], spacing: 14) {
                ForEach(Array(Look.accents.enumerated()), id: \.offset) { _, accent in
                    let selected = lookModel.choice.accent == accent.id
                    Button {
                        lookModel.setAccent(accent.id)
                    } label: {
                        VStack(spacing: 6) {
                            Circle()
                                .fill(Color(rgb: accent.rgb))
                                .frame(width: 40, height: 40)
                                .overlay(
                                    Image(systemName: "checkmark")
                                        .font(.system(size: 15, weight: .bold))
                                        .foregroundStyle(.white)
                                        .opacity(selected ? 1 : 0)
                                )
                                .padding(3)
                                .overlay(Circle().stroke(selected ? Color(rgb: accent.rgb) : .clear, lineWidth: 2))
                            Text(prefAccentName(accent.id))
                                .font(.kcLabel)
                                .foregroundStyle(selected ? Palette.text : Palette.dim)
                                .lineLimit(1)
                        }
                        .frame(maxWidth: .infinity)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(prefAccentName(accent.id))
                    .accessibilityAddTraits(selected ? .isSelected : [])
                }
            }
            .padding(16)
        }
    }

    // MARK: App icon

    private var iconPanel: some View {
        Panel {
            VStack(alignment: .leading, spacing: 12) {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 72), spacing: 10)], spacing: 14) {
                    ForEach(AppIcons.all) { option in
                        let selected = icon == option
                        Button {
                            choose(option)
                        } label: {
                            VStack(spacing: 6) {
                                PrefIconThumb(name: option.preview)
                                    .frame(width: 56, height: 56)
                                    .clipShape(RoundedRectangle(cornerRadius: 13, style: .continuous))
                                    .padding(3)
                                    .overlay(
                                        RoundedRectangle(cornerRadius: 16, style: .continuous)
                                            .stroke(selected ? colors.accent : .clear, lineWidth: 2)
                                    )
                                Text(option.label)
                                    .font(.kcLabel)
                                    .foregroundStyle(selected ? Palette.text : Palette.dim)
                                    .lineLimit(1)
                                    .minimumScaleFactor(0.8)
                            }
                            .frame(maxWidth: .infinity)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(option.label)
                        .accessibilityAddTraits(selected ? .isSelected : [])
                    }
                }
                Text(AppIcons.supportsChange ? L("app_icon_note") : L("ios_icon_unsupported"))
                    .font(.kcCaption)
                    .foregroundStyle(Palette.dim)
            }
            .padding(16)
        }
        .opacity(AppIcons.supportsChange ? 1 : 0.6)
        .disabled(!AppIcons.supportsChange)
    }

    private func choose(_ option: AppIcons.Icon) {
        guard option != icon else { return }
        Task { @MainActor in
            do {
                try await AppIcons.set(option)
                icon = option
            } catch {
                Toaster.shared.show(error.localizedDescription)
            }
        }
    }

    // MARK: Background

    private var backgroundPanel: some View {
        let wallpaper = lookModel.wallpaper
        let customName: String? = {
            if case .custom(let name) = wallpaper { return name }
            return nil
        }()
        return Panel {
            VStack(alignment: .leading, spacing: 16) {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 96), spacing: 10)], spacing: 14) {
                    ForEach(Look.backdrops, id: \.self) { id in
                        PrefWallpaperTile(label: prefBackdropName(id), selected: wallpaper == .clouds(id), action: {
                            lookModel.setWallpaper(id)
                        }) {
                            // Flattened into one picture: a dozen soft gradients per tile are slow to draw as layers.
                            PrefCloudsPreview(backdrop: id, colors: colors).drawingGroup()
                        }
                    }
                    ForEach(Look.photos, id: \.self) { id in
                        PrefWallpaperTile(label: prefPhotoName(id), selected: wallpaper == .photo(id), action: {
                            lookModel.setWallpaper("photo:\(id)")
                        }) {
                            PrefPicturePreview(wallpaper: .photo(id), version: 0)
                        }
                    }
                    PhotoPickerButton(onPick: choosePicture) {
                        PrefWallpaperTile(label: L("your_picture"), selected: customName != nil, action: nil) {
                            if customName != nil {
                                PrefPicturePreview(wallpaper: wallpaper, version: lookModel.pictureVersion)
                            } else {
                                ZStack {
                                    Palette.field
                                    Image(systemName: "photo.badge.plus").font(.system(size: 20)).foregroundStyle(Palette.mute)
                                }
                            }
                        }
                    }
                    .buttonStyle(.plain)
                }
                if case .clouds = wallpaper {
                    EmptyView()
                } else {
                    VStack(spacing: 12) {
                        PrefLevelRow(label: L("picture_blur"), value: lookModel.choice.blur) { value, done in
                            Look.shared.setPictureLook(blur: value, dim: Look.shared.choice.dim, done: done)
                        }
                        PrefLevelRow(label: L(lookModel.light ? "picture_lighten" : "picture_dim"), value: lookModel.choice.dim) { value, done in
                            Look.shared.setPictureLook(blur: Look.shared.choice.blur, dim: value, done: done)
                        }
                    }
                }
                if let customName {
                    QuietButton(L("ios_appearance_picture_remove"), color: Palette.danger) {
                        removePicture(customName)
                    }
                }
            }
            .padding(16)
        }
    }

    /// The picture chosen as the background, or why it can't be.
    private func choosePicture(_ photo: PickedPhoto) {
        Task { @MainActor in
            if let data = await photo.data() {
                if let problem = Look.shared.choosePicture(data) { Toaster.shared.show(problem) }
            } else {
                Toaster.shared.show(L("picture_unreadable"))
            }
        }
    }

    /// Back to the default background, and the picture's file is not kept.
    private func removePicture(_ name: String) {
        Look.shared.setWallpaper("violet")
        if let file = Look.shared.pictureFile(name) { try? FileManager.default.removeItem(at: file) }
    }
}

// MARK: - Pieces

/// A wallpaper in the grid: a small preview with its name under it, ringed when it is the one in use.
private struct PrefWallpaperTile<Preview: View>: View {
    let label: String
    let selected: Bool
    var action: (() -> Void)?
    private let preview: Preview
    @Environment(\.look) private var look

    init(label: String, selected: Bool, action: (() -> Void)?, @ViewBuilder preview: () -> Preview) {
        self.label = label
        self.selected = selected
        self.action = action
        self.preview = preview()
    }

    var body: some View {
        if let action {
            Button(action: action) { content }.buttonStyle(.plain)
        } else {
            content
        }
    }

    private var content: some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        return VStack(spacing: 6) {
            // The tile's own size comes first; the preview fills it and is cut to it, so a wide picture can't push the
            // tile out of its column.
            Color.clear
                .frame(maxWidth: .infinity)
                .aspectRatio(1.5, contentMode: .fit)
                .overlay { preview }
                .clipShape(shape)
                .overlay(shape.stroke(selected ? look.accent : Palette.line, lineWidth: selected ? 2 : 1))
                .overlay(alignment: .topTrailing) {
                    if selected {
                        Image(systemName: "checkmark.circle.fill")
                            .font(.system(size: 18))
                            .foregroundStyle(.white, look.accent)
                            .padding(5)
                    }
                }
            Text(label)
                .font(.kcLabel)
                .foregroundStyle(selected ? Palette.text : Palette.dim)
                .lineLimit(1)
        }
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

/// The colour clouds of a backdrop, as the screen draws them, small.
private struct PrefCloudsPreview: View {
    let backdrop: String
    let colors: LookColors

    var body: some View {
        GeometryReader { proxy in
            let longer = max(proxy.size.width, proxy.size.height)
            ZStack {
                LinearGradient(colors: [colors.glow, Palette.background], startPoint: .topLeading, endPoint: UnitPoint(x: 0.55, y: 0.55))
                ForEach(Array(Look.clouds(backdrop, colors: colors).enumerated()), id: \.offset) { _, cloud in
                    Rectangle().fill(RadialGradient(
                        stops: [
                            .init(color: cloud.color.opacity(cloud.strength), location: 0),
                            .init(color: cloud.color.opacity(cloud.strength * 0.45), location: 0.45),
                            .init(color: cloud.color.opacity(0), location: 1),
                        ],
                        center: UnitPoint(x: cloud.x, y: cloud.y),
                        startRadius: 0,
                        endRadius: cloud.radius * longer
                    ))
                }
            }
            .background(Palette.background)
        }
    }
}

/// A bundled or chosen picture, small. Read off the main thread; `version` draws it again when the same name got new bytes.
private struct PrefPicturePreview: View {
    let wallpaper: Look.Wallpaper
    let version: Int
    @State private var image: UIImage?

    init(wallpaper: Look.Wallpaper, version: Int) {
        self.wallpaper = wallpaper
        self.version = version
        // One already made shows at once, without a blank first frame.
        _image = State(initialValue: PrefThumbnails.cached(wallpaper))
    }

    var body: some View {
        ZStack {
            Palette.field
            if let image {
                Image(uiImage: image).resizable().scaledToFill()
            }
        }
        .clipped()
        .task(id: "\(String(describing: wallpaper))#\(version)") {
            image = await PrefThumbnails.load(wallpaper)
        }
    }
}

/// Small pictures for the grid, kept by name. (Not `Look`'s own cache, which holds the one the screen draws.)
private enum PrefThumbnails {
    private static let cache = NSCache<NSString, UIImage>()

    static func cached(_ wallpaper: Look.Wallpaper) -> UIImage? {
        cache.object(forKey: "\(wallpaper)" as NSString)
    }

    static func load(_ wallpaper: Look.Wallpaper) async -> UIImage? {
        let key = "\(wallpaper)" as NSString
        if let cached = cache.object(forKey: key) { return cached }
        let url: URL?
        switch wallpaper {
        case .photo(let id):
            url = Bundle.main.url(forResource: id, withExtension: "jpg", subdirectory: "backgrounds")
        case .custom(let name):
            url = await MainActor.run { Look.shared.pictureFile(name) }
        case .clouds:
            url = nil
        }
        guard let url else { return nil }
        let image = await Task.detached(priority: .utility) { thumbnail(url) }.value
        if let image { cache.setObject(image, forKey: key) }
        return image
    }

    private static func thumbnail(_ url: URL) -> UIImage? {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: 360,
        ]
        guard let cg = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
        return UIImage(cgImage: cg)
    }
}

/// A slider with its name and value, for a picture's blur and darkening: it changes the screen as it moves and syncs when let go.
private struct PrefLevelRow: View {
    let label: String
    let value: Int
    let onChange: (Int, Bool) -> Void
    @State private var live: Double?
    @Environment(\.look) private var look

    var body: some View {
        let shown = live ?? Double(value)
        VStack(spacing: 2) {
            HStack {
                Text(label).font(PrefFont.title).foregroundStyle(Palette.text)
                Spacer()
                Text("\(Int(shown.rounded()))%").font(.geistMono(13)).foregroundStyle(Palette.dim)
            }
            Slider(
                value: Binding(get: { live ?? Double(value) }, set: { next in
                    live = next
                    onChange(Int(next.rounded()), false)
                }),
                in: 0...100,
                step: 1
            ) { editing in
                if !editing {
                    onChange(Int((live ?? Double(value)).rounded()), true)
                    live = nil
                }
            }
            .tint(look.accent)
        }
    }
}

/// An app icon's preview, decoded and drawn at its small size off the main thread once, then kept.
private struct PrefIconThumb: View {
    let name: String
    @State private var image: UIImage?
    @Environment(\.displayScale) private var scale

    init(name: String) {
        self.name = name
        _image = State(initialValue: PrefIconThumbs.cache.object(forKey: name as NSString))
    }

    var body: some View {
        ZStack {
            if let image {
                Image(uiImage: image).resizable().scaledToFit()
            } else {
                Palette.field
            }
        }
        .task(id: name) {
            guard image == nil else { return }
            image = await PrefIconThumbs.load(name, side: 56 * scale)
        }
    }
}

private enum PrefIconThumbs {
    static let cache = NSCache<NSString, UIImage>()

    static func load(_ name: String, side: CGFloat) async -> UIImage? {
        if let cached = cache.object(forKey: name as NSString) { return cached }
        let image = await Task.detached(priority: .userInitiated) { () -> UIImage? in
            guard let full = UIImage(named: name) else { return nil }
            return full.preparingThumbnail(of: CGSize(width: side, height: side)) ?? full
        }.value
        if let image { cache.setObject(image, forKey: name as NSString) }
        return image
    }
}
