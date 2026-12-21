// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import KeycoveCore

/// Read off the main thread too. Look keeps it current.
enum ThemeFlag {
    static var light = false
}

/// Fixed colours. The accent comes from @Environment(\.look).
enum Palette {
    private static func pick(_ dark: UInt32, _ light: UInt32) -> Color { Color(rgb: ThemeFlag.light ? light : dark) }
    static var background: Color { pick(0x0D0D14, 0xF1F1F6) }
    static var surface: Color { pick(0x161621, 0xFBFBFD) }
    static var field: Color { pick(0x1B1B27, 0xF4F4F8) }
    static var raised: Color { pick(0x20202D, 0xFFFFFF) }
    static var line: Color { pick(0x282838, 0xDADAE4) }
    static var text: Color { pick(0xF0F0F5, 0x16161F) }
    static var dim: Color { pick(0xACACC0, 0x3C3C4F) }
    static var mute: Color { pick(0x77778E, 0x5C5C70) }
    static var success: Color { pick(0x3DD68C, 0x12915A) }
    static var warn: Color { pick(0xF5B83D, 0xB06A00) }
    static var danger: Color { pick(0xF2555A, 0xD5353B) }

    /// Light on the dark theme, dark on the light one (edges, faint marks).
    static func ink(_ alpha: Double) -> Color {
        ThemeFlag.light ? Color.black.opacity(alpha * 0.7) : Color.white.opacity(alpha)
    }

    static var scheme: ColorScheme { ThemeFlag.light ? .light : .dark }
}

// MARK: - Type

extension Font {
    /// Geist (bundled): `.geist(16)`, `.geist(22, .semibold)`. Scales with Dynamic Type.
    static func geist(_ size: CGFloat, _ weight: Font.Weight = .regular, relativeTo style: Font.TextStyle = .body) -> Font {
        let name: String
        switch weight {
        case .bold, .heavy, .black: name = "Geist-Bold"
        case .semibold: name = "Geist-SemiBold"
        case .medium: name = "Geist-Medium"
        default: name = "Geist-Regular"
        }
        return .custom(name, size: size, relativeTo: style)
    }

    static func geistMono(_ size: CGFloat = 16, relativeTo style: Font.TextStyle = .body) -> Font {
        .custom("GeistMono-Medium", size: size, relativeTo: style)
    }

    static let kcLargeTitle = Font.geist(30, .bold, relativeTo: .largeTitle)
    static let kcTitle = Font.geist(22, .semibold, relativeTo: .title2)
    static let kcHeadline = Font.geist(17, .semibold, relativeTo: .headline)
    static let kcBody = Font.geist(16, .regular, relativeTo: .body)
    static let kcBodyMedium = Font.geist(16, .medium, relativeTo: .body)
    static let kcCallout = Font.geist(15, .regular, relativeTo: .callout)
    static let kcCaption = Font.geist(13, .regular, relativeTo: .caption)
    static let kcLabel = Font.geist(12, .medium, relativeTo: .caption2)
    static let kcButton = Font.geist(16, .semibold, relativeTo: .body)
}

// MARK: - Backdrop

/// Pre-rendered off the main thread (BackdropArt) so it's one layer during transitions;
/// drawn live until that picture is ready.
struct Backdrop: View {
    @ObservedObject private var look = Look.shared
    @ObservedObject private var art = BackdropArt.shared

    var body: some View {
        GeometryReader { proxy in
            let size = proxy.size
            let colors = look.colors
            ZStack {
                if let pictures = art.pictures(for: size) {
                    Image(uiImage: pictures.full)
                        .resizable()
                        .frame(width: size.width, height: size.height)
                } else {
                    Palette.background
                    switch look.wallpaper {
                    case .clouds(let id):
                        CloudsLayer(backdrop: id, colors: colors)
                    case .photo, .custom:
                        PictureLayer(look: look, size: size)
                    }
                }
            }
            .frame(width: size.width, height: size.height)
            .clipped()
        }
        .ignoresSafeArea()
        .allowsHitTesting(false)
    }
}

private struct CloudsLayer: View {
    let backdrop: String
    let colors: LookColors

    var body: some View {
        GeometryReader { proxy in
            let longer = max(proxy.size.width, proxy.size.height)
            ZStack {
                LinearGradient(
                    colors: [colors.glow, Palette.background],
                    startPoint: .topLeading,
                    endPoint: UnitPoint(x: 0.55, y: 0.55)
                )
                ForEach(Array(Look.clouds(backdrop, colors: colors).enumerated()), id: \.offset) { _, cloud in
                    Rectangle()
                        .fill(RadialGradient(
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
        }
    }
}

private struct PictureLayer: View {
    @ObservedObject var look: Look
    let size: CGSize
    @Environment(\.displayScale) private var scale

    var body: some View {
        let side = Int(max(size.width, size.height) * scale)
        let blur = look.choice.blur
        // Desktop blurs by blur × 0.45 px at 960 px; scale to the longer side.
        let radius = CGFloat(blur) * 0.45 / 960 * max(size.width, size.height)
        ZStack {
            if let image = look.image(for: look.wallpaper, maxSide: max(side, 1)) {
                Image(uiImage: image)
                    .resizable()
                    .scaledToFill()
                    .frame(width: size.width, height: size.height)
                    .scaleEffect(blur > 0 ? 1.06 : 1)
                    .blur(radius: radius)
                    .clipped()
                    .id(look.pictureVersion)
            }
            // The veil keeps text readable on bright pictures; white on the light theme.
            if let veil = BackdropArt.veil(dim: look.choice.dim, light: look.light, own: look.isOwnPicture) {
                let shade = Color(white: veil.shade)
                LinearGradient(
                    colors: [shade.opacity(veil.top), shade.opacity(veil.bottom)],
                    startPoint: .top,
                    endPoint: .bottom
                )
            }
        }
    }
}

// MARK: - Screens

/// While following the system, the app sets no scheme, so the environment holds the system's.
struct SystemSchemeReader: View {
    @Environment(\.colorScheme) private var scheme
    @ObservedObject private var look = Look.shared

    var body: some View {
        Color.clear
            .onAppear(perform: update)
            .onChangeCompat(of: scheme) { _, _ in update() }
            .onChangeCompat(of: look.theme) { _, _ in update() }
    }

    private func update() {
        if look.theme == "system" { look.setSystemLight(scheme == .light) }
    }
}

extension View {
    /// Backdrop behind, see-through bars and lists. Before iOS 16 LegacyAppearance does this app-wide.
    @ViewBuilder
    func keycoveScreen() -> some View {
        if #available(iOS 16.0, *) {
            self
                .background(Backdrop())
                .toolbarBackground(.hidden, for: .navigationBar)
                .toolbarColorScheme(Palette.scheme, for: .navigationBar)
                .scrollContentBackground(.hidden)
        } else {
            self.background(Backdrop())
        }
    }
}

/// Covers the app in the switcher and under system prompts.
struct PrivacyCover: View {
    @ObservedObject private var look = Look.shared
    @ObservedObject private var art = BackdropArt.shared

    var body: some View {
        GeometryReader { proxy in
            ZStack {
                // Opaque underneath: a live blur thins out at the edges.
                Palette.background
                // Pre-drawn frost so the cover appears at once; live blur until it's ready.
                if let frost = art.frost(for: proxy.size) {
                    Image(decorative: frost, scale: 1)
                        .resizable()
                        .interpolation(.medium)
                        .frame(width: proxy.size.width, height: proxy.size.height)
                } else {
                    Backdrop().blur(radius: 30)
                }
                (look.light ? Color.white.opacity(0.25) : Color.black.opacity(0.30))
                VStack(spacing: 14) {
                    Image(AppIcons.current().preview)
                        .resizable()
                        .frame(width: 96, height: 96)
                        .clipShape(RoundedRectangle(cornerRadius: 22, style: .continuous))
                        .shadow(color: .black.opacity(0.30), radius: 18, y: 6)
                    Text(verbatim: "Keycove")
                        .font(.kcTitle)
                        .foregroundStyle(Palette.text)
                }
            }
            .frame(width: proxy.size.width, height: proxy.size.height)
            .clipped()
        }
        .ignoresSafeArea()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

// MARK: - Glass

/// Dark enough for light text on bright pictures, light enough to show the backdrop on the dark
/// default. The light theme uses a milky pane instead.
enum GlassLook {
    static let lightPane = 0.55
    static let lightSheen = 0.35
    static let shade = 0.30
    /// Tinted panes keep some shade or they wash out on light pictures.
    static let tintedShade = 0.22
    static let tint = 0.20
    static let sheen = 0.07
    static let edgeTop = 0.16
    static let edgeBottom = 0.05
    /// Extra shade on a light backdrop: thin material turns pale grey over white.
    static let lightShade = 0.40
}

extension View {
    /// Frosted pane: blurred backdrop, dark shade, top sheen and light edge, as on desktop/Android.
    /// `floating` blurs live (Liquid Glass on iOS 26, thin material before) for content under it.
    /// In-content panes stay frosted: Liquid Glass is for controls and turns light on bright pictures.
    @ViewBuilder
    func glass<S: InsettableShape>(_ shape: S, tint: Color? = nil, floating: Bool = false) -> some View {
        if #available(iOS 26.0, *), floating {
            self
                .background(FloatingShade(shape: shape))
                .glassEffect(tint.map { Glass.regular.tint($0.opacity(0.35)) } ?? .regular, in: shape)
        } else {
            self
                .background { GlassPane(shape: shape, tint: tint, live: floating) }
                .overlay(
                    shape.strokeBorder(
                        LinearGradient(
                            colors: ThemeFlag.light
                                ? [Color.black.opacity(0.07), Color.black.opacity(0.10)]
                                : [Color.white.opacity(GlassLook.edgeTop), Color.white.opacity(GlassLook.edgeBottom)],
                            startPoint: .top,
                            endPoint: .bottom
                        ),
                        lineWidth: 1
                    )
                )
        }
    }

    /// Shadow keeps text on the backdrop readable; on light pictures a wider dark glow too.
    func onBackdrop() -> some View {
        modifier(BackdropText())
    }
}

private struct BackdropText: ViewModifier {
    @ObservedObject private var look = Look.shared

    func body(content: Content) -> some View {
        if look.light {
            // Dark text on a light backdrop needs no shadow.
            content
        } else {
            darkBody(content)
        }
    }

    private func darkBody(_ content: Content) -> some View {
        let light = look.backdropLight
        return content
            .shadow(color: Color.black.opacity(0.55 + 0.35 * light), radius: 3, x: 0, y: 1)
            // Rasterized with its shadow: Core Animation shadows are recomputed every scroll frame.
            // The padding leaves room for the shadow.
            .padding(4)
            .drawingGroup()
            .padding(-4)
            // On light pictures light text sits on a small dark frosted pane, drawn past its edges.
            .background {
                if light > 0.3 {
                    let shape = RoundedRectangle(cornerRadius: 8, style: .continuous)
                    ZStack {
                        FrostPane(corner: .rounded(8, continuous: true))
                        shape.fill(Color.black.opacity(0.25 + GlassLook.lightShade * light))
                    }
                    .padding(.horizontal, -7)
                    .padding(.vertical, -3)
                }
            }
    }
}

private struct FloatingShade<S: Shape>: View {
    let shape: S
    @ObservedObject private var look = Look.shared

    var body: some View {
        if look.light {
            shape.fill(Color.white.opacity(GlassLook.lightPane))
        } else {
            shape.fill(Color.black.opacity(GlassLook.tintedShade + GlassLook.lightShade * look.backdropLight))
        }
    }
}

/// `live`: system material blurs what moves behind (floating bars); else the cheap pre-drawn frost.
private struct GlassPane<S: Shape>: View {
    let shape: S
    let tint: Color?
    var live = false
    @ObservedObject private var look = Look.shared

    var body: some View {
        let extra = GlassLook.lightShade * look.backdropLight
        ZStack {
            if live {
                shape.fill(.ultraThinMaterial)
            } else if let corner = FrostCorner.of(shape) {
                FrostPane(corner: corner)
            } else {
                FrostPane(corner: .square).clipShape(shape)
            }
            if look.light {
                shape.fill(Color.white.opacity(GlassLook.lightPane))
            } else {
                shape.fill(Color.black.opacity((tint == nil ? GlassLook.shade : GlassLook.tintedShade) + extra))
            }
            if let tint { shape.fill(tint.opacity(GlassLook.tint)) }
            shape.fill(
                LinearGradient(
                    colors: [Color.white.opacity(look.light ? GlassLook.lightSheen : GlassLook.sheen), Color.white.opacity(0)],
                    startPoint: .top,
                    endPoint: UnitPoint(x: 0.5, y: 0.6)
                )
            )
        }
        // Material follows the theme, whatever the surrounding scheme.
        .environment(\.colorScheme, Palette.scheme)
    }
}

/// Text directly on the backdrop: a step brighter than inside a pane.
extension Palette {
    static var onBackdropText: Color { Color(rgb: ThemeFlag.light ? 0x2A2A3A : 0xC8C8D8) }
}
