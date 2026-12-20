import SwiftUI
import UIKit
import CoreImage
import KeycoveCore

// The backdrop drawn once into pictures, and the panes of glass that show it blurred without blurring anything live.
//
// A system material blurs what lies behind it on every frame: one blur per pane, and a list has a pane per row. On an
// older iPhone a list of them stutters as it opens and scrolls. The backdrop doesn't move behind the panes, so it is drawn
// once off the main thread (`BackdropArt`): at full size for the screen, and as a small, well blurred copy, the "frost".
// Each pane shows the part of the frost that lies under it (`FrostPane`), moved along by Core Animation as it scrolls.
// (Android draws its glass the same way.)

/// The two pictures of the backdrop for one size of screen.
struct BackdropPictures {
    /// The backdrop as `Backdrop` draws it.
    let full: UIImage
    /// The backdrop small and blurred: what a pane of glass shows through itself.
    let frost: CGImage
}

/// Draws the backdrop for the current look into pictures, off the main thread, and keeps them by look and screen size.
@MainActor
final class BackdropArt: ObservableObject {
    static let shared = BackdropArt()

    /// What the frost is drawn at: an eighth of the screen's points.
    nonisolated static let frostScale: CGFloat = 1.0 / 8
    /// How far the frost is blurred, in points: about what the system's thin material blurs.
    nonisolated static let frostBlur: CGFloat = 26
    /// The grey the thin material lays over what it blurs, in its dark look (measured against it on screen).
    nonisolated static let frostTint = UIColor(white: 0.27, alpha: 0.40)
    /// The light theme's: milky white.
    nonisolated static let lightFrostTint = UIColor(white: 1, alpha: 0.45)

    private var ready: [String: BackdropPictures] = [:]
    /// The order the pictures were made in, to drop the oldest.
    private var order: [String] = []
    /// The newest frost of each size, whatever the look: shown while the new look's is drawn.
    private var lastFrost: [String: CGImage] = [:]
    /// Sizes being drawn now, and what to draw next for each once that is done.
    private var drawing: Set<String> = []
    private var queued: [String: (key: String, recipe: Recipe)] = [:]

    private nonisolated static let queue = DispatchQueue(label: "dev.xacnio.keycove.backdrop", qos: .userInitiated)
    private nonisolated static let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)!
    private nonisolated static let context = CIContext(options: [
        .workingColorSpace: colorSpace,
        .outputColorSpace: colorSpace,
        .cacheIntermediates: false,
    ])

    private init() {}

    nonisolated static func sizeKey(_ size: CGSize) -> String {
        "\(Int(size.width.rounded()))x\(Int(size.height.rounded()))"
    }

    private func lookKey() -> String {
        let look = Look.shared
        let choice = look.choice
        return "\(choice.wallpaper)|\(choice.accent)|\(choice.blur)|\(choice.dim)|\(look.pictureVersion)|\(look.light)"
    }

    /// The pictures for a screen of `size` in the current look, or nil while they are drawn (then they are asked for, and
    /// the views that draw them are told when they are ready).
    func pictures(for size: CGSize) -> BackdropPictures? {
        guard size.width >= 1, size.height >= 1 else { return nil }
        let sizeKey = Self.sizeKey(size)
        let key = lookKey() + "#" + sizeKey
        if let found = ready[key] { return found }
        request(key: key, sizeKey: sizeKey, size: size)
        return nil
    }

    /// The frost for a screen of `size`: the current look's, or the last one drawn while it is on its way.
    func frost(for size: CGSize) -> CGImage? {
        pictures(for: size)?.frost ?? lastFrost[Self.sizeKey(size)]
    }

    /// Draws the pictures for the whole screen ahead of the first frame.
    func prepare(_ size: CGSize) {
        _ = pictures(for: size)
    }

    private func request(key: String, sizeKey: String, size: CGSize) {
        if queued[sizeKey]?.key == key { return }
        let recipe = Recipe(size: size, scale: UIScreen.main.scale)
        if drawing.contains(sizeKey) {
            queued[sizeKey] = (key, recipe)
            return
        }
        start(key: key, sizeKey: sizeKey, recipe: recipe)
    }

    private func start(key: String, sizeKey: String, recipe: Recipe) {
        drawing.insert(sizeKey)
        Self.queue.async {
            let made = Self.draw(recipe)
            DispatchQueue.main.async {
                MainActor.assumeIsolated { self.finished(key: key, sizeKey: sizeKey, pictures: made) }
            }
        }
    }

    private func finished(key: String, sizeKey: String, pictures: BackdropPictures?) {
        drawing.remove(sizeKey)
        if let pictures {
            ready[key] = pictures
            order.removeAll { $0 == key }
            order.append(key)
            while order.count > 6 { ready[order.removeFirst()] = nil }
            lastFrost[sizeKey] = pictures.frost
            objectWillChange.send()
            FrostRegistry.shared.setNeedsSync()
        }
        if let next = queued.removeValue(forKey: sizeKey), ready[next.key] == nil {
            start(key: next.key, sizeKey: sizeKey, recipe: next.recipe)
        }
    }

    // MARK: Drawing

    /// What the backdrop is drawn from, read from the look on the main thread.
    struct Recipe {
        struct Cloud {
            var center: CGPoint
            var radius: CGFloat
            var color: CGColor
            var strength: CGFloat
        }

        var size: CGSize
        var scale: CGFloat
        var background: CGColor
        var glow: CGColor?
        var clouds: [Cloud] = []
        var picture: URL?
        var pictureBlur: Int = 0
        var veil: LookVeil?
        var light = false

        @MainActor
        init(size: CGSize, scale: CGFloat) {
            let look = Look.shared
            self.size = size
            self.scale = scale
            background = UIColor(Palette.background).cgColor
            light = look.light
            switch look.wallpaper {
            case .clouds(let id):
                let colors = look.colors
                let longer = max(size.width, size.height)
                glow = UIColor(colors.glow).cgColor
                clouds = Look.clouds(id, colors: colors).map { cloud in
                    Cloud(
                        center: CGPoint(x: cloud.x * size.width, y: cloud.y * size.height),
                        radius: cloud.radius * longer,
                        color: UIColor(cloud.color).cgColor,
                        strength: CGFloat(cloud.strength)
                    )
                }
            case .photo, .custom:
                picture = look.pictureURL(look.wallpaper)
                pictureBlur = look.choice.blur
                veil = BackdropArt.veil(dim: look.choice.dim, light: look.light, own: look.isOwnPicture)
            }
        }
    }

    private nonisolated static func draw(_ recipe: Recipe) -> BackdropPictures? {
        let size = recipe.size
        // Clouds are soft all over: drawn at one pixel a point and stretched. A picture keeps the screen's sharpness.
        let picture = recipe.picture.flatMap { url -> CGImage? in
            guard let data = try? Data(contentsOf: url) else { return nil }
            let side = Int(max(size.width, size.height) * recipe.scale)
            return Look.downscaled(data, maxSide: max(side, 1))?.cgImage
        }
        let scale = picture == nil ? 1 : recipe.scale
        let blurred = picture.flatMap { blurredPicture($0, recipe: recipe, scale: scale) }
        let full = render(size: size, scale: scale) { context in
            let rect = CGRect(origin: .zero, size: size)
            context.setFillColor(recipe.background)
            context.fill(rect)
            if let blurred {
                UIImage(cgImage: blurred).draw(in: rect)
                veil(recipe, in: context, rect: rect)
            } else if recipe.picture != nil {
                veil(recipe, in: context, rect: rect)
            } else {
                clouds(recipe, in: context, rect: rect)
            }
        }
        guard let fullImage = full.cgImage else { return nil }

        // The frost: the same, an eighth of the size, blurred.
        let small = CGSize(width: max((size.width * frostScale).rounded(), 4), height: max((size.height * frostScale).rounded(), 4))
        let shrunk = render(size: small, scale: 1) { context in
            context.interpolationQuality = .high
            UIImage(cgImage: fullImage).draw(in: CGRect(origin: .zero, size: small))
        }
        guard let shrunkImage = shrunk.cgImage, let blurredSmall = blur(shrunkImage, radius: frostBlur * frostScale) else { return nil }
        let tinted = render(size: small, scale: 1) { context in
            UIImage(cgImage: blurredSmall).draw(in: CGRect(origin: .zero, size: small))
            context.setFillColor((recipe.light ? lightFrostTint : frostTint).cgColor)
            context.fill(CGRect(origin: .zero, size: small))
        }
        guard let frost = tinted.cgImage else { return nil }
        return BackdropPictures(full: UIImage(cgImage: fullImage, scale: scale, orientation: .up), frost: frost)
    }

    private nonisolated static func render(size: CGSize, scale: CGFloat, _ body: (CGContext) -> Void) -> UIImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = scale
        format.opaque = true
        format.preferredRange = .standard
        return UIGraphicsImageRenderer(size: size, format: format).image { body($0.cgContext) }
    }

    /// The colour clouds over a dark glow from the top left (`CloudsLayer`).
    private nonisolated static func clouds(_ recipe: Recipe, in context: CGContext, rect: CGRect) {
        if let glow = recipe.glow,
           let gradient = CGGradient(colorsSpace: colorSpace, colors: [glow, recipe.background] as CFArray, locations: [0, 1]) {
            context.drawLinearGradient(
                gradient,
                start: .zero,
                end: CGPoint(x: rect.width * 0.55, y: rect.height * 0.55),
                options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
            )
        }
        for cloud in recipe.clouds {
            let colors = [
                cloud.color.copy(alpha: cloud.strength),
                cloud.color.copy(alpha: cloud.strength * 0.45),
                cloud.color.copy(alpha: 0),
            ].compactMap { $0 }
            guard colors.count == 3,
                  let gradient = CGGradient(colorsSpace: colorSpace, colors: colors as CFArray, locations: [0, 0.45, 1]) else { continue }
            context.drawRadialGradient(gradient, startCenter: cloud.center, startRadius: 0, endCenter: cloud.center, endRadius: cloud.radius, options: [])
        }
    }

    /// The picture filling the screen, blurred as the look asks (`PictureLayer`).
    private nonisolated static func blurredPicture(_ image: CGImage, recipe: Recipe, scale: CGFloat) -> CGImage? {
        let size = recipe.size
        let zoom: CGFloat = recipe.pictureBlur > 0 ? 1.06 : 1
        let fill = max(size.width / CGFloat(image.width), size.height / CGFloat(image.height)) * zoom
        let drawn = CGSize(width: CGFloat(image.width) * fill, height: CGFloat(image.height) * fill)
        let placed = render(size: size, scale: scale) { context in
            context.interpolationQuality = .high
            UIImage(cgImage: image).draw(in: CGRect(
                x: (size.width - drawn.width) / 2, y: (size.height - drawn.height) / 2, width: drawn.width, height: drawn.height
            ))
        }
        guard let placedImage = placed.cgImage else { return nil }
        guard recipe.pictureBlur > 0 else { return placedImage }
        let radius = CGFloat(recipe.pictureBlur) * 0.45 / 960 * max(size.width, size.height)
        return blur(placedImage, radius: radius * scale) ?? placedImage
    }

    /// The veil over a picture dimmed by `dim` percent, by the shared rule: a gradient a little darker at the bottom,
    /// black (`shade` 0), or white on the light theme: Keycove's own pictures have light versions and need little of it;
    /// one of the person's own (`own`) may be dark, so it starts thicker, as dark text needs a light ground. nil at 0.
    nonisolated static func veil(dim: Int, light: Bool, own: Bool) -> LookVeil? {
        KeycoveCore.lookVeil(dim: UInt8(clamping: dim), light: light, own: own)
    }

    private nonisolated static func veil(_ recipe: Recipe, in context: CGContext, rect: CGRect) {
        guard let shades = recipe.veil else { return }
        let shade = CGFloat(shades.shade)
        guard let top = CGColor(colorSpace: colorSpace, components: [shade, shade, shade, CGFloat(shades.top)]),
              let bottom = CGColor(colorSpace: colorSpace, components: [shade, shade, shade, CGFloat(shades.bottom)]),
              let gradient = CGGradient(colorsSpace: colorSpace, colors: [top, bottom] as CFArray, locations: [0, 1]) else { return }
        context.drawLinearGradient(gradient, start: .zero, end: CGPoint(x: 0, y: rect.height), options: [])
    }

    /// A Gaussian blur that keeps the edges (the picture is stretched past them as it blurs).
    private nonisolated static func blur(_ image: CGImage, radius: CGFloat) -> CGImage? {
        let input = CIImage(cgImage: image)
        let output = input.clampedToExtent().applyingGaussianBlur(sigma: Double(radius)).cropped(to: input.extent)
        return context.createCGImage(output, from: input.extent)
    }
}

// MARK: - Panes

/// How a pane's corners are cut.
enum FrostCorner: Equatable {
    case square
    case rounded(CGFloat, continuous: Bool)
    case capsule

    /// The corners of the shapes the glass is cut to; nil for another shape (that pane is clipped to it instead).
    static func of<S: Shape>(_ shape: S) -> FrostCorner? {
        if let rounded = shape as? RoundedRectangle {
            return .rounded(min(rounded.cornerSize.width, rounded.cornerSize.height), continuous: rounded.style == .continuous)
        }
        if shape is Capsule || shape is Circle { return .capsule }
        if shape is Rectangle { return .square }
        return nil
    }
}

/// The frost under a pane of glass: the part of the blurred backdrop that lies behind the pane, cut to its corners.
struct FrostPane: UIViewRepresentable {
    var corner: FrostCorner

    func makeUIView(context: Context) -> FrostView {
        FrostView()
    }

    func updateUIView(_ view: FrostView, context: Context) {
        view.corner = corner
        FrostRegistry.shared.setNeedsSync()
    }
}

/// Shows its part of the screen's frost: the frost is its layer's picture, and `contentsRect` picks the part under it.
/// It follows every scroll view between it and its screen, so it stays in place while they scroll.
final class FrostView: UIView {
    var corner: FrostCorner = .square {
        didSet { if corner != oldValue { applyCorner() } }
    }

    /// The view of the screen the backdrop fills.
    private weak var screen: UIView?
    private var watches: [NSKeyValueObservation] = []

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        isOpaque = false
        layer.contentsGravity = .resize
        layer.minificationFilter = .linear
        layer.magnificationFilter = .linear
        accessibilityElementsHidden = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        watches = []
        guard window != nil else {
            FrostRegistry.shared.remove(self)
            screen = nil
            return
        }
        let screen = Self.screen(of: self)
        self.screen = screen
        var view = superview
        while let current = view, current !== screen {
            if let scroll = current as? UIScrollView {
                watches.append(scroll.observe(\.contentOffset, options: []) { scroll, _ in
                    MainActor.assumeIsolated { FrostRegistry.shared.setNeedsSync(scroll) }
                })
            }
            view = current.superview
        }
        FrostRegistry.shared.add(self)
        sync()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        applyCorner()
        FrostRegistry.shared.setNeedsSync()
    }

    private func applyCorner() {
        switch corner {
        case .square:
            layer.cornerRadius = 0
            layer.masksToBounds = false
        case .rounded(let radius, let continuous):
            layer.cornerRadius = radius
            layer.cornerCurve = continuous ? .continuous : .circular
            layer.masksToBounds = true
        case .capsule:
            layer.cornerRadius = min(bounds.width, bounds.height) / 2
            layer.cornerCurve = .circular
            layer.masksToBounds = true
        }
    }

    /// Puts the right part of the frost in the pane.
    func sync() {
        guard let screen, window != nil else { return }
        let size = screen.bounds.size
        guard size.width > 0, size.height > 0, bounds.width > 0, bounds.height > 0 else { return }
        let frost = BackdropArt.shared.frost(for: size)
        if (layer.contents as AnyObject?) !== frost { layer.contents = frost }
        let rect = convert(bounds, to: screen)
        let part = CGRect(
            x: rect.minX / size.width, y: rect.minY / size.height,
            width: rect.width / size.width, height: rect.height / size.height
        )
        if layer.contentsRect != part { layer.contentsRect = part }
    }

    /// The view of the screen around `view`: the first view controller up the chain that is a screen of its own (the root,
    /// one in a navigation stack or a column, or one presented), whose view the backdrop fills.
    private static func screen(of view: UIView) -> UIView {
        var responder: UIResponder? = view
        while let current = responder {
            if let controller = current as? UIViewController, let own = controller.viewIfLoaded {
                let parent = controller.parent
                if parent == nil || parent is UINavigationController || parent is UISplitViewController || parent is UITabBarController {
                    return own
                }
            }
            responder = current.next
        }
        return view.window ?? view
    }
}

/// Every pane on screen. They are put in place once per frame, before Core Animation draws it, whenever something moved:
/// a scroll view scrolled, a pane came, went or changed size, or the frost was drawn again.
@MainActor
final class FrostRegistry {
    static let shared = FrostRegistry()

    private let views = NSHashTable<FrostView>.weakObjects()
    private let scrolled = NSHashTable<UIScrollView>.weakObjects()
    private var needed = false
    private var observer: CFRunLoopObserver?

    private init() {}

    func add(_ view: FrostView) {
        views.add(view)
        setNeedsSync()
    }

    func remove(_ view: FrostView) {
        views.remove(view)
    }

    func setNeedsSync(_ scroll: UIScrollView? = nil) {
        needed = true
        if let scroll { scrolled.add(scroll) }
        if observer == nil { watchRunLoop() }
    }

    private func watchRunLoop() {
        // Just before Core Animation's own commit (order 2 000 000), so the panes move in the same frame as the list.
        let observer = CFRunLoopObserverCreateWithHandler(nil, CFRunLoopActivity.beforeWaiting.rawValue, true, 1_999_000) { _, _ in
            MainActor.assumeIsolated { FrostRegistry.shared.syncIfNeeded() }
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
        self.observer = observer
    }

    private func syncIfNeeded() {
        guard needed else { return }
        needed = false
        // A list lays its rows out for the new offset first, so the panes of rows that just came in are measured where they are.
        for scroll in scrolled.allObjects { scroll.layoutIfNeeded() }
        scrolled.removeAllObjects()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for view in views.allObjects { view.sync() }
        CATransaction.commit()
    }
}

// MARK: - Shadows

/// A soft shadow under a shape, drawn from the shape's outline: Core Animation doesn't have to work out the outline of
/// what is drawn on every frame, as it does for `.shadow` on a view.
struct ShapeShadow: UIViewRepresentable {
    var corner: FrostCorner
    var color: Color = .black
    var opacity: Double
    var radius: CGFloat
    var y: CGFloat = 0

    func makeUIView(context: Context) -> ShadowView {
        ShadowView()
    }

    func updateUIView(_ view: ShadowView, context: Context) {
        view.corner = corner
        view.layer.shadowColor = UIColor(color).cgColor
        view.layer.shadowOpacity = Float(opacity)
        view.layer.shadowRadius = radius
        view.layer.shadowOffset = CGSize(width: 0, height: y)
        view.setNeedsLayout()
    }

    final class ShadowView: UIView {
        var corner: FrostCorner = .square

        override init(frame: CGRect) {
            super.init(frame: frame)
            isUserInteractionEnabled = false
            backgroundColor = .clear
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError() }

        override func layoutSubviews() {
            super.layoutSubviews()
            let radius: CGFloat
            switch corner {
            case .square: radius = 0
            case .rounded(let value, _): radius = value
            case .capsule: radius = min(bounds.width, bounds.height) / 2
            }
            layer.shadowPath = UIBezierPath(roundedRect: bounds, cornerRadius: radius).cgPath
        }
    }
}

extension View {
    /// `ShapeShadow` behind the view.
    func shapeShadow(_ corner: FrostCorner, color: Color = .black, opacity: Double, radius: CGFloat, y: CGFloat = 0) -> some View {
        background(ShapeShadow(corner: corner, color: color, opacity: opacity, radius: radius, y: y))
    }
}
