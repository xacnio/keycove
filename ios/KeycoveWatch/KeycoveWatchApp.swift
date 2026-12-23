// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI

/// Shows the codes the iPhone sent, computed locally. The vault stays on the iPhone.
@main
struct KeycoveWatchApp: App {
    @StateObject private var store = CodeStore.shared
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            CodeList()
                .environmentObject(store)
                .tint(store.accent)
                .preferredColorScheme(.dark)
                .onChange(of: phase) { now in if now == .active { store.wake() } }
        }
    }
}

struct CodeList: View {
    @EnvironmentObject private var store: CodeStore
    @State private var path: [String] = CodeList.openAtLaunch.map { [$0] } ?? []

    /// Debug only: `-KeycoveOpen <id>` opens that code at launch (simulator testing).
    private static var openAtLaunch: String? {
        #if DEBUG
        let arguments = ProcessInfo.processInfo.arguments
        if let index = arguments.firstIndex(of: "-KeycoveOpen"), index + 1 < arguments.count { return arguments[index + 1] }
        #endif
        return nil
    }

    var body: some View {
        NavigationStack(path: $path) {
            content
                .navigationDestination(for: String.self) { id in
                    if let code = store.codes.first(where: { $0.id == id }) {
                        CodeDetail(code: code)
                    }
                }
        }
    }

    @ViewBuilder
    private var content: some View {
        Group {
            if store.needsPasscode {
                EmptyCodes(symbol: "lock", title: L("ios_watch_passcode_title"), text: L("ios_watch_passcode"))
            } else if store.codes.isEmpty {
                EmptyCodes(symbol: "iphone", title: L("ios_watch_empty_title"), text: L("ios_watch_empty"))
            } else {
                // One clock for every row.
                TimelineView(.periodic(from: .now, by: 1)) { context in
                    List {
                        // The heading keeps the first code clear of the clock.
                        Section(header: Text("Keycove").font(.footnote).foregroundColor(store.accent)) {
                            ForEach(store.codes) { code in
                                NavigationLink(value: code.id) {
                                    CodeRow(code: code, now: StoreDemo.shown(context.date))
                                }
                            }
                        }
                    }
                }
                .modifier(StoreDemoScroll())
            }
        }
    }
}

/// Red in the last five seconds.
private func codeColor(_ remaining: Double, _ accent: Color) -> Color {
    remaining <= 5 ? .red : accent
}

/// Shown for a code while the wrist is down (Always On).
private func hiddenCode(_ digits: Int) -> String {
    groupedCode(String(repeating: "•", count: digits))
}

struct CodeRow: View {
    @EnvironmentObject private var store: CodeStore
    /// Always On: the wrist is down and anyone can read the screen.
    @Environment(\.isLuminanceReduced) private var dimmed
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
                        Text(dimmed ? "•••" : code.account)
                            .font(.caption2)
                            .foregroundColor(.secondary)
                            .lineLimit(1)
                    }
                }
            }
            if let totp {
                let remaining = totp.remaining(at: now)
                HStack(spacing: 6) {
                    Text(dimmed ? hiddenCode(totp.digits) : groupedCode(totp.code(at: now)))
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

struct CodeDetail: View {
    @EnvironmentObject private var store: CodeStore
    @Environment(\.isLuminanceReduced) private var dimmed
    let code: WatchCode

    var body: some View {
        TimelineView(.periodic(from: .now, by: 1)) { context in
            let now = StoreDemo.shown(context.date)
            let totp = code.totp
            let remaining = totp?.remaining(at: now) ?? 0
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
                        Text(dimmed ? "•••" : code.account)
                            .font(.caption2)
                            .foregroundColor(.secondary)
                            .lineLimit(1)
                    }
                    if let totp {
                        Text(dimmed ? hiddenCode(totp.digits) : groupedCode(totp.code(at: now)))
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

/// Rounded-rect outline from the top middle, clockwise, up to `fraction`.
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

/// The iPhone's icon or tile; older iPhone builds send neither, so the colour comes from the title.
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

    /// The iPhone's letter (empty: none), else the title's first character.
    private var letter: String {
        if let initial = code.initial { return initial.isEmpty ? "?" : initial }
        return code.title.first.map { String($0).uppercased() } ?? "•"
    }

    private var tile: Color {
        if let color = code.color, color != 0 { return Color(rgb: color) }
        return Color(hue: hue, saturation: 0.55, brightness: 0.75)
    }

    /// Stable across launches, unlike hashValue. For older iPhone builds.
    private var hue: Double {
        let sum = code.title.unicodeScalars.reduce(0) { ($0 &* 31 &+ Int($1.value)) & 0xffff }
        return Double(sum % 360) / 360
    }
}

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
    let symbol: String
    let title: String
    let text: String

    var body: some View {
        ScrollView {
            VStack(spacing: 8) {
                Image(systemName: symbol)
                    .font(.system(size: 30))
                    .foregroundColor(store.accent)
                Text(title)
                    .font(.headline)
                    .multilineTextAlignment(.center)
                Text(text)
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
