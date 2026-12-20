import SwiftUI
import KeycoveCore

// The drawn payment card (Android's `CardArt.kt`): front and back, a thumbnail for lists, and the detail's card
// section that turns over on a tap or a sideways drag. Every size on the card scales with its width, as on the desktop
// (designed at 360 wide), and none of it follows Dynamic Type: the card does not grow, so larger text must not push the
// bottom line out of it.

/// Width to height of a payment card.
let cardRatio: CGFloat = 1.586

private func white(_ alpha: Double) -> Color { Color.white.opacity(alpha) }

private func hsl(_ h: Double, _ s: Double, _ l: Double, _ alpha: Double = 1) -> Color {
    HSL(h: h, s: s, l: l).color.opacity(alpha)
}

private func cardGradient(_ colors: CardColors) -> LinearGradient {
    LinearGradient(colors: [Color(rgb: colors.top), Color(rgb: colors.bottom)], startPoint: .topLeading, endPoint: .bottomTrailing)
}

private func geist(_ size: CGFloat, _ weight: String = "Regular") -> Font { .custom("Geist-\(weight)", fixedSize: size) }
private func geistMono(_ size: CGFloat) -> Font { .custom("GeistMono-Medium", fixedSize: size) }

/// What the card shows, from the number lookup.
struct CardLook {
    var colors: CardColors
    var issuer: String?
    var productLine: String
    /// The network's key for its mark (`visa`, `mastercard`, `amex`), or its name when the library doesn't know it.
    var network: String?
}

/// A card-shaped area: `content` gets the scale (width ÷ 360) and fills it.
private struct CardCanvas<Content: View>: View {
    let content: (CGFloat) -> Content

    init(@ViewBuilder content: @escaping (CGFloat) -> Content) {
        self.content = content
    }

    var body: some View {
        Color.clear
            .aspectRatio(cardRatio, contentMode: .fit)
            .overlay {
                GeometryReader { proxy in
                    content(proxy.size.width / 360)
                        .frame(width: proxy.size.width, height: proxy.size.height)
                }
            }
    }
}

// MARK: - Front

/// The front of the card. Each printed value copies itself through `onCopy` ("number", "holder", "expiry") when given;
/// `reveal` shows the whole number; `accessory` sits at the end of the number line.
struct CardFront: View {
    let look: CardLook
    let digits: String
    let formatted: String
    let holder: String
    let expiry: String
    let reveal: Bool
    var onCopy: ((String) -> Void)?
    var accessory: AnyView?

    var body: some View {
        CardCanvas { k in
            let shape = RoundedRectangle(cornerRadius: 14 * k, style: .continuous)
            // The library reads the expiry as every platform does (`MM/YY`, `MM/YYYY`, with `/`, `-`, `.` or a space).
            let expired = KeycoveCore.cardExpiryState(expiry: expiry) == "expired"
            VStack(alignment: .leading, spacing: 0) {
                HStack(alignment: .top, spacing: 12 * k) {
                    VStack(alignment: .leading, spacing: 2 * k) {
                        let bank = look.issuer ?? (digits.count >= 6 ? L("itm_card") : "")
                        Text(bank).font(geist(15 * k, "SemiBold")).foregroundStyle(white(0.95)).lineLimit(1)
                        if !look.productLine.isEmpty {
                            Text(look.productLine).font(geist(10.5 * k)).foregroundStyle(white(0.62)).lineLimit(1)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    Image(systemName: "wave.3.right")
                        .font(.system(size: 17 * k))
                        .foregroundStyle(white(0.7))
                }
                Spacer(minLength: 0)
                CardChip(k: k)
                Spacer(minLength: 0)
                HStack(spacing: 0) {
                    CardPrinted(key: "number", onCopy: onCopy, k: k) {
                        Text(KeycoveCore.printedCardNumber(digits: digits, formatted: formatted, reveal: reveal).replacingOccurrences(of: " ", with: "  "))
                            .font(geistMono(18 * k)).foregroundStyle(white(0.94))
                            .lineLimit(1).minimumScaleFactor(0.5)
                    }
                    Spacer(minLength: 0)
                    if let accessory { accessory }
                }
                Spacer(minLength: 0)
                HStack(alignment: .bottom, spacing: 18 * k) {
                    VStack(alignment: .leading, spacing: 3 * k) {
                        CardCaption(text: L("itm_card_holder_caption"), k: k)
                        CardPrinted(key: "holder", onCopy: holder.isEmpty ? nil : onCopy, k: k) {
                            // One line that shrinks to fit a long name, and only then ends in "…".
                            Text((holder.isEmpty ? L("itm_card_full_name") : holder).uppercased())
                                .font(geist(12 * k, "Medium"))
                                .foregroundStyle(white(holder.isEmpty ? 0.45 : 0.92))
                                .lineLimit(1).minimumScaleFactor(0.62)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    VStack(alignment: .leading, spacing: 3 * k) {
                        if expired {
                            Text(L("itm_card_expired_caption")).font(geist(8.5 * k, "Bold")).foregroundStyle(hsl(0, 0.95, 0.78))
                        } else {
                            CardCaption(text: L("itm_card_valid_thru"), k: k)
                        }
                        CardPrinted(key: "expiry", onCopy: expiry.isEmpty ? nil : onCopy, k: k) {
                            let text = Text(expiry.isEmpty ? L("itm_card_mm_yy") : expiry)
                                .font(geistMono(12 * k)).lineLimit(1)
                            if expired {
                                text.foregroundStyle(Color.white)
                                    .padding(.horizontal, 4 * k)
                                    .background(RoundedRectangle(cornerRadius: 3 * k).fill(hsl(0, 0.85, 0.5, 0.85)))
                            } else {
                                text.foregroundStyle(white(expiry.isEmpty ? 0.45 : 0.92))
                            }
                        }
                    }
                    .fixedSize()
                    ZStack(alignment: .bottomTrailing) {
                        if let network = look.network { NetworkMark(network: network, k: k) }
                    }
                    .frame(height: 30 * k, alignment: .bottomTrailing)
                    .fixedSize(horizontal: true, vertical: false)
                }
            }
            .padding(.horizontal, 22 * k)
            .padding(.vertical, 18 * k)
            .background(cardGradient(look.colors))
            .clipShape(shape)
            .overlay(shape.stroke(white(0.09), lineWidth: 1))
        }
    }
}

private struct CardCaption: View {
    let text: String
    let k: CGFloat

    var body: some View {
        Text(text).font(geist(8.5 * k, "Medium")).foregroundStyle(white(0.5)).lineLimit(1)
    }
}

/// A printed value that copies itself when tapped.
private struct CardPrinted<Content: View>: View {
    let key: String
    let onCopy: ((String) -> Void)?
    let k: CGFloat
    let content: Content

    init(key: String, onCopy: ((String) -> Void)?, k: CGFloat, @ViewBuilder content: () -> Content) {
        self.key = key
        self.onCopy = onCopy
        self.k = k
        self.content = content()
    }

    var body: some View {
        if let onCopy {
            Button { onCopy(key) } label: {
                content
                    .padding(.horizontal, 6 * k).padding(.vertical, 3 * k)
                    .frame(minHeight: 24 * k)
                    .contentShape(RoundedRectangle(cornerRadius: 5 * k))
            }
            .buttonStyle(.plain)
            .padding(.leading, -6 * k)
        } else {
            content
        }
    }
}

/// The contact chip.
private struct CardChip: View {
    let k: CGFloat

    var body: some View {
        VStack(spacing: 5 * k) {
            ForEach(0..<3, id: \.self) { _ in
                Rectangle().fill(hsl(40, 0.35, 0.28, 0.55)).frame(height: max(1 * k, 1))
            }
        }
        .padding(.horizontal, 3 * k)
        .frame(width: 36 * k, height: 27 * k)
        .background(LinearGradient(colors: [hsl(43, 0.55, 0.78), hsl(40, 0.45, 0.52)], startPoint: .topLeading, endPoint: .bottomTrailing))
        .clipShape(RoundedRectangle(cornerRadius: 5 * k, style: .continuous))
    }
}

// MARK: - Back

/// A secret printed on the back: its caption, the value (or dots) and its buttons.
struct BackValue {
    var label: String
    var shown: String
    var revealed: Bool
    var onReveal: () -> Void
    var onCopy: () -> Void
}

/// The back: magnetic stripe, the signature panel with the security code, then the PIN.
struct CardBack: View {
    let look: CardLook
    let values: [BackValue]

    var body: some View {
        CardCanvas { k in
            let shape = RoundedRectangle(cornerRadius: 14 * k, style: .continuous)
            VStack(alignment: .leading, spacing: 10 * k) {
                Rectangle().fill(Color.black.opacity(0.92)).frame(height: 36 * k)
                VStack(alignment: .leading, spacing: 6 * k) {
                    ForEach(Array(values.enumerated()), id: \.offset) { index, value in
                        BackValueBox(value: value, signature: index == 0, k: k)
                    }
                }
                .padding(.horizontal, 20 * k)
                Spacer(minLength: 0)
                HStack(alignment: .bottom) {
                    Text(look.issuer ?? "").font(geist(10 * k)).foregroundStyle(white(0.55)).lineLimit(1)
                    Spacer(minLength: 0)
                    if let network = look.network { NetworkMark(network: network, k: k * 0.8) }
                }
                .padding(.horizontal, 20 * k)
            }
            .padding(.top, 18 * k)
            .padding(.bottom, 16 * k)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(cardGradient(look.colors))
            .clipShape(shape)
            .overlay(shape.stroke(white(0.09), lineWidth: 1))
        }
    }
}

private struct BackValueBox: View {
    let value: BackValue
    let signature: Bool
    let k: CGFloat

    var body: some View {
        VStack(alignment: .leading, spacing: 3 * k) {
            Text(value.label).font(geist(8.5 * k, "Medium")).foregroundStyle(white(0.55))
            HStack(spacing: 4 * k) {
                if signature {
                    signatureStrip
                }
                Button(action: value.onCopy) {
                    Text(value.shown)
                        .font(.custom("GeistMono-Medium", fixedSize: 14 * k))
                        .foregroundStyle(hsl(0, 0, 0.1))
                        .padding(.horizontal, 10 * k)
                        .frame(minWidth: 58 * k, minHeight: 28 * k)
                        .background(RoundedRectangle(cornerRadius: 4 * k).fill(hsl(0, 0, 0.97)))
                }
                .buttonStyle(.plain)
                .offset(x: signature ? -4 : 0)
                CardRoundButton(symbol: value.revealed ? "eye.slash" : "eye", action: value.onReveal)
                CardRoundButton(symbol: "doc.on.doc", action: value.onCopy)
                if !signature { Spacer(minLength: 0) }
            }
        }
    }

    /// The signature strip, rounded on its leading side only.
    @ViewBuilder private var signatureStrip: some View {
        let fill = LinearGradient(colors: [hsl(0, 0, 0.9), hsl(0, 0, 0.8)], startPoint: .leading, endPoint: .trailing)
        if #available(iOS 16.0, *) {
            UnevenRoundedRectangle(topLeadingRadius: 4 * k, bottomLeadingRadius: 4 * k, bottomTrailingRadius: 0, topTrailingRadius: 0)
                .fill(fill)
                .frame(height: 28 * k)
        } else {
            LeadingRoundedRectangle(radius: 4 * k)
                .fill(fill)
                .frame(height: 28 * k)
        }
    }
}

/// A rectangle with its leading corners rounded, for iOS 15 (`UnevenRoundedRectangle` is iOS 16's).
private struct LeadingRoundedRectangle: Shape {
    let radius: CGFloat

    func path(in rect: CGRect) -> Path {
        Path(UIBezierPath(
            roundedRect: rect,
            byRoundingCorners: [.topLeft, .bottomLeft],
            cornerRadii: CGSize(width: radius, height: radius)
        ).cgPath)
    }
}

/// A round button drawn on the card.
struct CardRoundButton: View {
    let symbol: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 16))
                .foregroundStyle(white(0.85))
                .frame(width: 36, height: 36)
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
    }
}

// MARK: - Network marks

/// The network's mark: a wordmark, or Mastercard's (and Maestro's) two circles. `network` is its key (`CardSummary.networkKey`,
/// `CardInfo.networkKey`); a name, for a network the library doesn't know, is printed as it is.
struct NetworkMark: View {
    let network: String
    let k: CGFloat
    /// A wordmark wider than the space it is given shrinks to fit it (a small square tile); otherwise it keeps its size.
    var fits = false

    var body: some View {
        switch network {
        case "mastercard", "maestro":
            let circle = 26 * k
            let right = network == "mastercard" ? Color(rgb: 0xF79E1B) : Color(rgb: 0x00A2E5)
            HStack(spacing: -circle * 0.38) {
                Circle().fill(Color(rgb: 0xEB001B)).frame(width: circle, height: circle)
                Circle().fill(right.opacity(0.88)).frame(width: circle, height: circle)
            }
        case "visa":
            word(Text("VISA").font(geist(22 * k, "Bold")).italic().foregroundStyle(white(0.95)))
        case "troy":
            word(Text("troy").font(geist(22 * k, "Bold")).foregroundStyle(white(0.95)))
        case "amex":
            word(
                Text("AMEX").font(geist(12 * k, "Bold")).foregroundStyle(white(0.95))
                    .padding(.horizontal, 5 * k).padding(.vertical, 3 * k)
                    .background(RoundedRectangle(cornerRadius: 3 * k).fill(Color(rgb: 0x1F72CD)))
            )
        default:
            word(Text(KeycoveCore.cardNetworkName(network: network)).font(geist(13 * k, "Bold")).foregroundStyle(white(0.95)))
        }
    }

    @ViewBuilder
    private func word<V: View>(_ mark: V) -> some View {
        if fits {
            mark.lineLimit(1).minimumScaleFactor(0.3)
        } else {
            mark.fixedSize()
        }
    }
}

/// A card's badge in lists and headers, as the desktop draws it: a square tile the size and corner of the other tiles,
/// on the bank's colour, with the network's mark in the middle.
struct CardTile: View {
    let colors: CardColors
    let network: String?
    let size: CGFloat

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: size * 0.25, style: .continuous)
        ZStack {
            if let network { NetworkMark(network: network, k: size / 70, fits: true) }
        }
        .padding(size * 0.1)
        .frame(width: size, height: size)
        // The gradient filled into the shape rather than clipped to it: a list of cards then needs no mask per row.
        .background(shape.fill(cardGradient(colors)))
        .overlay(shape.stroke(white(0.1), lineWidth: 1))
    }
}

// MARK: - The detail's card section

/// Both sides of the card: tap it or drag it sideways to turn it over; its printed values copy themselves.
struct CardSection: View {
    let full: ItemFull
    @ObservedObject var context: DetailContext

    /// The card's turn in degrees at rest: a multiple of 180. A drag adds to it while it lasts.
    @State private var rest: Double = 0
    @State private var dragged: Double = 0
    @State private var width: CGFloat = 360

    private var angle: Double { rest + dragged }

    private var showsBack: Bool {
        let turn = ((angle.truncatingRemainder(dividingBy: 360)) + 360).truncatingRemainder(dividingBy: 360)
        return turn > 90 && turn < 270
    }

    @ViewBuilder var body: some View {
        if let info = full.card { content(info) }
    }

    private func content(_ info: CardInfo) -> some View {
        let card = full.input.card
        let digits = card.number.filter { $0.isNumber }
        let look = CardLook(colors: info.colors, issuer: info.issuer, productLine: info.productLine, network: info.networkKey ?? info.network)
        return VStack(alignment: .leading, spacing: 8) {
            let date = card.expiry.trimmingCharacters(in: .whitespaces)
            // A card saved before the library read `MM-YY` and the like has no stored state yet: read its expiry here.
            let state = full.expiry ?? KeycoveCore.cardExpiryState(expiry: card.expiry)
            if state == "expired" {
                Banner(text: L("itm_card_expired", date), color: Palette.danger, symbol: "clock")
            } else if state == "soon" {
                Banner(text: L("itm_card_soon", date), color: Palette.warn, symbol: "clock")
            }
            ZStack {
                if !showsBack {
                    CardFront(
                        look: look, digits: digits, formatted: info.formatted, holder: card.holder, expiry: card.expiry,
                        reveal: context.isRevealed("card.number"),
                        onCopy: { key in
                            switch key {
                            case "number": context.copy(digits, secret: true)
                            case "holder": context.copy(card.holder, secret: false)
                            default: context.copy(card.expiry, secret: false)
                            }
                        },
                        accessory: digits.isEmpty ? nil : AnyView(
                            CardRoundButton(symbol: context.isRevealed("card.number") ? "eye.slash" : "eye") {
                                context.toggle("card.number")
                            }
                        )
                    )
                } else {
                    CardBack(look: look, values: backValues(card))
                        .rotation3DEffect(.degrees(180), axis: (x: 0, y: 1, z: 0))
                }
            }
            .frame(maxWidth: 420)
            .frame(maxWidth: .infinity)
            .background(GeometryReader { proxy in
                Color.clear
                    .onAppear { width = proxy.size.width }
                    .onChangeCompat(of: proxy.size.width) { _, new in width = new }
            })
            .rotation3DEffect(.degrees(angle), axis: (x: 0, y: 1, z: 0), perspective: 0.5)
            .contentShape(Rectangle())
            .onTapGesture { flip() }
            // Dragging across the whole card turns it half way round; a quarter of that is enough.
            .simultaneousGesture(
                DragGesture(minimumDistance: 8)
                    .onChanged { value in
                        // Mostly vertical drags belong to the page's scrolling.
                        guard abs(value.translation.width) > abs(value.translation.height) else { dragged = 0; return }
                        dragged = min(max(Double(value.translation.width / max(width, 1)) * 180, -180), 180)
                    }
                    .onEnded { value in
                        let moved = value.translation.width
                        let sideways = abs(moved) > abs(value.translation.height)
                        withAnimation(.easeOut(duration: 0.3)) {
                            if sideways && abs(moved) > width / 4 { rest += moved > 0 ? 180 : -180 }
                            dragged = 0
                        }
                    }
            )
            HStack(alignment: .center) {
                Text(L("itm_card_hint")).font(.kcLabel).foregroundStyle(Palette.mute)
                    .frame(maxWidth: .infinity, alignment: .leading)
                ItemIconButton(symbol: "arrow.left.arrow.right", label: L("itm_flip")) { flip() }
            }
        }
    }

    private func flip() {
        withAnimation(.easeInOut(duration: 0.45)) {
            rest = ((rest + dragged) / 180).rounded() * 180 + 180
            dragged = 0
        }
    }

    private func backValues(_ card: CardInput) -> [BackValue] {
        var values: [BackValue] = []
        if !card.cvv.isEmpty {
            let shown = context.isRevealed("card.cvv")
            values.append(BackValue(
                label: L("itm_card_security_code"),
                shown: shown ? card.cvv : String(repeating: "•", count: min(max(card.cvv.count, 3), 6)),
                revealed: shown,
                onReveal: { context.toggle("card.cvv") },
                onCopy: { context.copy(card.cvv, secret: true) }
            ))
        }
        if !card.pin.isEmpty {
            let shown = context.isRevealed("card.pin")
            values.append(BackValue(
                label: "PIN",
                shown: shown ? card.pin : String(repeating: "•", count: min(max(card.pin.count, 3), 6)),
                revealed: shown,
                onReveal: { context.toggle("card.pin") },
                onCopy: { context.copy(card.pin, secret: true) }
            ))
        }
        return values
    }
}
