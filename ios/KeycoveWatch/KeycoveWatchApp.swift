import SwiftUI

/// Keycove on the Apple Watch: the one-time codes the iPhone sent, nothing else. The codes are made here
/// from their `otpauth://` links; the vault stays on the iPhone.
@main
struct KeycoveWatchApp: App {
    @StateObject private var store = CodeStore.shared

    var body: some Scene {
        WindowGroup {
            NavigationView {
                CodeList()
            }
            .environmentObject(store)
            .tint(store.accent)
            .preferredColorScheme(.dark)
        }
    }
}

struct CodeList: View {
    @EnvironmentObject private var store: CodeStore
    /// The code open in the big view.
    @State private var opened: String? = CodeList.openAtLaunch

    /// Simulator testing: `-KeycoveOpen <id>` opens that code's big view at launch (debug builds only).
    private static var openAtLaunch: String? {
        #if DEBUG
        let arguments = ProcessInfo.processInfo.arguments
        if let index = arguments.firstIndex(of: "-KeycoveOpen"), index + 1 < arguments.count { return arguments[index + 1] }
        #endif
        return nil
    }

    var body: some View {
        Group {
            if store.codes.isEmpty {
                EmptyCodes()
            } else {
                // One clock for every row, each second.
                TimelineView(.periodic(from: .now, by: 1)) { context in
                    List {
                        // A small heading, so the first code isn't under the clock.
                        Section(header: Text("Keycove").font(.footnote).foregroundColor(store.accent)) {
                            ForEach(store.codes) { code in
                                NavigationLink(destination: CodeDetail(code: code), tag: code.id, selection: $opened) {
                                    CodeRow(code: code, now: context.date)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The code's colour: the accent, red in the last five seconds.
private func codeColor(_ remaining: Double, _ accent: Color) -> Color {
    remaining <= 5 ? .red : accent
}

struct CodeRow: View {
    @EnvironmentObject private var store: CodeStore
    let code: WatchCode
    let now: Date

    var body: some View {
        let totp = code.totp
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 6) {
                SiteIcon(code: code, size: 24)
                VStack(alignment: .leading, spacing: 0) {
                    Text(code.title.isEmpty ? "—" : code.title)
                        .font(.headline)
                        .lineLimit(1)
                    if !code.account.isEmpty {
                        Text(code.account)
                            .font(.caption2)
                            .foregroundColor(.secondary)
                            .lineLimit(1)
                    }
                }
            }
            if let totp {
                let remaining = totp.remaining(at: now)
                HStack(spacing: 6) {
                    Text(groupedCode(totp.code(at: now)))
                        .font(.system(size: 26, weight: .semibold, design: .monospaced))
                        .foregroundColor(remaining <= 5 ? .red : .primary)
                        .lineLimit(1)
                        .minimumScaleFactor(0.5)
                    Spacer(minLength: 0)
                    Countdown(fraction: remaining / Double(totp.period), seconds: Int(remaining.rounded(.up)),
                              color: codeColor(remaining, store.accent))
                }
            } else {
                Text(L("ios_watch_bad_code")).font(.caption2).foregroundColor(.secondary)
            }
        }
        .padding(.vertical, 4)
        .accessibilityElement(children: .combine)
    }
}

/// One code on the whole screen: the seconds run down along the screen's edge.
struct CodeDetail: View {
    @EnvironmentObject private var store: CodeStore
    let code: WatchCode

    var body: some View {
        TimelineView(.periodic(from: .now, by: 1)) { context in
            let totp = code.totp
            let remaining = totp?.remaining(at: context.date) ?? 0
            let color = codeColor(remaining, store.accent)
            ZStack {
                if let totp {
                    EdgeRing(fraction: remaining / Double(totp.period))
                        .stroke(color, style: StrokeStyle(lineWidth: 4, lineCap: .round))
                        .ignoresSafeArea()
                }
                VStack(spacing: 3) {
                    SiteIcon(code: code, size: 36)
                    Text(code.title.isEmpty ? "—" : code.title)
                        .font(.headline)
                        .lineLimit(1)
                    if !code.account.isEmpty {
                        Text(code.account)
                            .font(.caption2)
                            .foregroundColor(.secondary)
                            .lineLimit(1)
                    }
                    if let totp {
                        Text(groupedCode(totp.code(at: context.date)))
                            .font(.system(size: 34, weight: .semibold, design: .monospaced))
                            .foregroundColor(remaining <= 5 ? .red : .primary)
                            .lineLimit(1)
                            .minimumScaleFactor(0.5)
                        Text(L("ios_watch_seconds", Int(remaining.rounded(.up))))
                            .font(.footnote.monospacedDigit())
                            .foregroundColor(color)
                    } else {
                        Text(L("ios_watch_bad_code")).font(.caption2).foregroundColor(.secondary)
                    }
                }
                .padding(.horizontal, 10)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

/// The screen's outline, a rounded rectangle, drawn from the top middle clockwise as far as `fraction` goes.
struct EdgeRing: Shape {
    var fraction: Double

    func path(in rect: CGRect) -> Path {
        let inset = rect.insetBy(dx: 2, dy: 2)
        let radius = min(inset.width, inset.height) * 0.24
        var outline = Path()
        outline.move(to: CGPoint(x: inset.midX, y: inset.minY))
        outline.addLine(to: CGPoint(x: inset.maxX - radius, y: inset.minY))
        outline.addArc(center: CGPoint(x: inset.maxX - radius, y: inset.minY + radius), radius: radius,
                       startAngle: .degrees(-90), endAngle: .degrees(0), clockwise: false)
        outline.addLine(to: CGPoint(x: inset.maxX, y: inset.maxY - radius))
        outline.addArc(center: CGPoint(x: inset.maxX - radius, y: inset.maxY - radius), radius: radius,
                       startAngle: .degrees(0), endAngle: .degrees(90), clockwise: false)
        outline.addLine(to: CGPoint(x: inset.minX + radius, y: inset.maxY))
        outline.addArc(center: CGPoint(x: inset.minX + radius, y: inset.maxY - radius), radius: radius,
                       startAngle: .degrees(90), endAngle: .degrees(180), clockwise: false)
        outline.addLine(to: CGPoint(x: inset.minX, y: inset.minY + radius))
        outline.addArc(center: CGPoint(x: inset.minX + radius, y: inset.minY + radius), radius: radius,
                       startAngle: .degrees(180), endAngle: .degrees(270), clockwise: false)
        outline.closeSubpath()
        return outline.trimmedPath(from: 0, to: max(0, min(1, fraction)))
    }
}

/// The site's icon from the iPhone, or the letter on the colour the iPhone draws (an older iPhone build sends neither: the
/// title's first letter on a colour of its own).
struct SiteIcon: View {
    @EnvironmentObject private var store: CodeStore
    let code: WatchCode
    let size: CGFloat

    var body: some View {
        Group {
            if let icon = store.icons[code.id] {
                switch icon.look {
                case .full:
                    Image(uiImage: icon.image).resizable().scaledToFill()
                case .light, .inset:
                    ZStack {
                        Color(rgb: icon.look == .light ? 0xE4E4E7 : 0x2A2A3A)
                        Image(uiImage: icon.image).resizable().scaledToFit().frame(width: size * 0.66, height: size * 0.66)
                    }
                }
            } else {
                ZStack {
                    tile
                    Text(letter)
                        .font(.system(size: size * 0.5, weight: .semibold, design: .rounded))
                        .foregroundColor(.white)
                }
            }
        }
        .frame(width: size, height: size)
        .clipShape(Circle())
        .accessibilityHidden(true)
    }

    /// The iPhone's letter (empty when the title has none), else the title's first character.
    private var letter: String {
        if let initial = code.initial { return initial.isEmpty ? "?" : initial }
        return code.title.first.map { String($0).uppercased() } ?? "•"
    }

    /// The iPhone's tile colour, else one from the title.
    private var tile: Color {
        if let color = code.color, color != 0 { return Color(rgb: color) }
        return Color(hue: hue, saturation: 0.55, brightness: 0.75)
    }

    /// A steady hue from the title (the same on every launch, unlike `hashValue`), for an older iPhone build's codes.
    private var hue: Double {
        let sum = code.title.unicodeScalars.reduce(0) { ($0 &* 31 &+ Int($1.value)) & 0xffff }
        return Double(sum % 360) / 360
    }
}

/// The seconds left, as a ring that empties.
struct Countdown: View {
    let fraction: Double
    let seconds: Int
    let color: Color

    var body: some View {
        ZStack {
            Circle().stroke(color.opacity(0.25), lineWidth: 3)
            Circle()
                .trim(from: 0, to: max(0, min(1, fraction)))
                .stroke(color, style: StrokeStyle(lineWidth: 3, lineCap: .round))
                .rotationEffect(.degrees(-90))
            Text("\(seconds)")
                .font(.system(size: 11, weight: .semibold, design: .rounded))
                .monospacedDigit()
        }
        .frame(width: 26, height: 26)
    }
}

struct EmptyCodes: View {
    @EnvironmentObject private var store: CodeStore

    var body: some View {
        ScrollView {
            VStack(spacing: 8) {
                Image(systemName: "iphone")
                    .font(.system(size: 30))
                    .foregroundColor(store.accent)
                Text(L("ios_watch_empty_title"))
                    .font(.headline)
                    .multilineTextAlignment(.center)
                Text(L("ios_watch_empty"))
                    .font(.footnote)
                    .foregroundColor(.secondary)
                    .multilineTextAlignment(.center)
            }
            .frame(maxWidth: .infinity)
            .padding(.top, 8)
        }
        .navigationTitle("Keycove")
    }
}
