import SwiftUI

/// The fixed colours of Keycove's dark look. The accent and what comes from it are in
/// `@Environment(\.look)` (see `LookColors`), so they follow the person's choice.
enum Palette {
    static let background = Color(rgb: 0x0D0D14)
    static let surface = Color(rgb: 0x161621)
    static let field = Color(rgb: 0x1B1B27)
    static let raised = Color(rgb: 0x20202D)
    static let line = Color(rgb: 0x282838)
    static let text = Color(rgb: 0xF0F0F5)
    static let dim = Color(rgb: 0xACACC0)
    static let mute = Color(rgb: 0x77778E)
    static let success = Color(rgb: 0x3DD68C)
    static let warn = Color(rgb: 0xF5B83D)
    static let danger = Color(rgb: 0xF2555A)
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

/// What lies behind the screens, as chosen in `Look`: colour clouds over a dark glow from the top left,
/// or a picture under a dark veil so text stays readable.
///
/// Drawn once into a picture off the main thread (`BackdropArt`), so a screen's backdrop is one layer to draw as it slides
/// in; the layers below draw it live for the moment that picture is on its way (a new look, a new size of screen).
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
        let dim = Double(look.choice.dim) / 100
        // The desktop blurs by blur × 0.45 px on a picture 960 px long: the same share of the longer side.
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
            // The veil keeps text readable on a bright picture; a little darker at the bottom.
            if dim > 0 {
                LinearGradient(
                    colors: [Color.black.opacity(dim * 0.84), Color.black.opacity(min(dim * 1.16, 1))],
                    startPoint: .top,
                    endPoint: .bottom
                )
            }
        }
    }
}

// MARK: - Screens

extension View {
    /// Every screen of the open vault, and the setup and lock screens: the backdrop behind, the navigation bar
    /// see-through, scrolling lists and forms without their own background. (Before iOS 16 the bar and the lists are made
    /// see-through for the whole app at launch, `LegacyAppearance`.)
    @ViewBuilder
    func keycoveScreen() -> some View {
        if #available(iOS 16.0, *) {
            self
                .background(Backdrop())
                .toolbarBackground(.hidden, for: .navigationBar)
                .toolbarColorScheme(.dark, for: .navigationBar)
                .scrollContentBackground(.hidden)
        } else {
            self.background(Backdrop())
        }
    }
}

/// Covers the app in the app switcher and while the system's prompts are up.
struct PrivacyCover: View {
    @Environment(\.look) private var look

    var body: some View {
        ZStack {
            Backdrop()
            Image("Preview-violet")
                .resizable()
                .frame(width: 84, height: 84)
                .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
        }
    }
}

// MARK: - Glass

/// How dark a pane of glass is under its content: enough that light text reads on a bright picture with no veil,
/// light enough that the backdrop's colours still show through on the dark default.
enum GlassLook {
    static let shade = 0.30
    /// A tinted pane (a chosen tile) keeps some shade under its colour, or it would wash out on a light picture.
    static let tintedShade = 0.22
    static let tint = 0.20
    static let sheen = 0.07
    static let edgeTop = 0.16
    static let edgeBottom = 0.05
    /// Shade added on a light backdrop (`Look.backdropLight` 1: a white picture with no veil). The thin material turns pale
    /// grey over white, and light text needs the pane dark again.
    static let lightShade = 0.40
}

extension View {
    /// A pane of frosted glass behind the view, cut to `shape`: the backdrop blurred (the frost, see `FrostPane`), a dark
    /// shade over it so light text reads on any picture, a faint sheen from the top and a light edge (as the desktop and
    /// Android draw their glass). `tint` colours it a little (a selected tile).
    ///
    /// `floating`: a control that floats over the content (the bottom bar). What scrolls under it must show blurred, so it
    /// blurs live: Liquid Glass on iOS 26, with a shade under its content, the system's thin material before. Panes in the
    /// content stay frosted, as Liquid Glass is for controls, and on a bright picture it turns light under white text.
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
                            colors: [Color.white.opacity(GlassLook.edgeTop), Color.white.opacity(GlassLook.edgeBottom)],
                            startPoint: .top,
                            endPoint: .bottom
                        ),
                        lineWidth: 1
                    )
                )
        }
    }

    /// Text that sits right on the backdrop (a section's label, a count, an empty list's words): a soft dark shadow, and
    /// on a light picture a wider dark glow too, keeps it readable; on the dark default it is lost in the dark.
    func onBackdrop() -> some View {
        modifier(BackdropText())
    }
}

private struct BackdropText: ViewModifier {
    @ObservedObject private var look = Look.shared

    func body(content: Content) -> some View {
        let light = look.backdropLight
        content
            .shadow(color: Color.black.opacity(0.55 + 0.35 * light), radius: 3, x: 0, y: 1)
            // Drawn once into a picture of its own, shadow and all: a shadow left to Core Animation is worked out again on
            // every frame a list scrolls. The padding leaves the shadow room inside that picture.
            .padding(4)
            .drawingGroup()
            .padding(-4)
            // On a light picture a shadow is not enough under light text: it sits on a small pane of dark frosted glass,
            // drawn past its edges (the negative padding), so nothing moves when the backdrop changes.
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

/// The shade under a floating pane of Liquid Glass, darker on a light backdrop.
private struct FloatingShade<S: Shape>: View {
    let shape: S
    @ObservedObject private var look = Look.shared

    var body: some View {
        shape.fill(Color.black.opacity(GlassLook.tintedShade + GlassLook.lightShade * look.backdropLight))
    }
}

/// The layers of a pane of glass (see `glass`). `live`: the system's material blurs what is behind it as it moves (a
/// floating bar); otherwise the pane shows the backdrop's frost, which costs nothing to draw.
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
            shape.fill(Color.black.opacity((tint == nil ? GlassLook.shade : GlassLook.tintedShade) + extra))
            if let tint { shape.fill(tint.opacity(GlassLook.tint)) }
            shape.fill(
                LinearGradient(
                    colors: [Color.white.opacity(GlassLook.sheen), Color.white.opacity(0)],
                    startPoint: .top,
                    endPoint: UnitPoint(x: 0.5, y: 0.6)
                )
            )
        }
        // The material's dark look, whatever the screen around asks for.
        .environment(\.colorScheme, .dark)
    }
}

/// Text colours for what lies right on the backdrop: a step brighter than inside a pane, as there is no glass under it.
extension Palette {
    static let onBackdropText = Color(rgb: 0xC8C8D8)
}
