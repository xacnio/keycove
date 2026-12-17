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
struct Backdrop: View {
    @ObservedObject private var look = Look.shared

    var body: some View {
        GeometryReader { proxy in
            let size = proxy.size
            let colors = look.colors
            ZStack {
                Palette.background
                switch look.wallpaper {
                case .clouds(let id):
                    CloudsLayer(backdrop: id, colors: colors)
                case .photo, .custom:
                    PictureLayer(look: look, size: size)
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
    /// see-through, scrolling lists and forms without their own background.
    func keycoveScreen() -> some View {
        self
            .background(Backdrop())
            .toolbarBackground(.hidden, for: .navigationBar)
            .toolbarColorScheme(.dark, for: .navigationBar)
            .scrollContentBackground(.hidden)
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
