// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import UIKit
import KeycoveCore

// Live OTP codes: one shared clock, one fetch per period, ring driven by Core Animation.

/// Ticks on each second's edge for every live code on screen.
@MainActor
final class TotpClock: ObservableObject {
    static let shared = TotpClock()

    @Published private(set) var second = TotpClock.wallSecond()

    private nonisolated static func wallSecond() -> Int { Int(Date().timeIntervalSince1970) }

    private init() {
        let start = Date(timeIntervalSince1970: floor(Date().timeIntervalSince1970) + 1)
        let timer = Timer(fire: start, interval: 1, repeats: true) { _ in
            MainActor.assumeIsolated { TotpClock.shared.tick() }
        }
        timer.tolerance = 0.05
        RunLoop.main.add(timer, forMode: .common)
        NotificationCenter.default.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { TotpClock.shared.tick() }
        }
    }

    private func tick() {
        // Paused during thumb drags: incoming rows are busy enough. Catches up after.
        if ScrollThumbView.anyDragging { return }
        let now = Self.wallSecond()
        if now != second { second = now }
    }
}

/// The countdown comes from the clock, so the item is decrypted once a period, not per second.
@MainActor
enum TotpCache {
    private struct Entry {
        let code: String
        let period: UInt32
        let until: Int
    }

    private static var entries: [String: Entry] = [:]

    static func code(_ id: String, at second: Int) -> TotpCode? {
        if let entry = entries[id], second < entry.until {
            return TotpCode(code: entry.code, remaining: UInt32(entry.until - second), period: entry.period)
        }
        guard let fresh = try? KeycoveCore.totpCode(id: id) else {
            entries[id] = nil
            return nil
        }
        entries[id] = Entry(code: fresh.code, period: fresh.period, until: Int(Date().timeIntervalSince1970) + Int(max(fresh.remaining, 1)))
        return fresh
    }

    static func code(_ id: String) -> TotpCode? {
        code(id, at: Int(Date().timeIntervalSince1970))
    }

    /// After items change (edited secret) or the vault locks.
    static func clear() {
        entries.removeAll()
    }
}

/// Redraws once a second; keep `content` small.
struct TotpTicker<Content: View>: View {
    let id: String
    @ViewBuilder let content: (TotpCode?) -> Content
    @ObservedObject private var clock = TotpClock.shared

    var body: some View {
        content(TotpCache.code(id, at: clock.second))
    }
}

/// Core Animation drains it from the wall-clock position, so frames cost nothing.
struct CountdownRing: View {
    let period: UInt32
    var low = false
    var size: CGFloat = 22
    @Environment(\.look) private var look

    /// The share of the current period still left at `date`, 1 → 0.
    static func fraction(period: UInt32, at date: Date = Date()) -> Double {
        let length = Double(max(period, 1))
        let now = date.timeIntervalSince1970
        return (length - now.truncatingRemainder(dividingBy: length)) / length
    }

    var body: some View {
        CountdownRingLayer(period: period, color: UIColor(low ? Palette.danger : look.accent), lineWidth: 2.5)
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

private struct CountdownRingLayer: UIViewRepresentable {
    let period: UInt32
    let color: UIColor
    let lineWidth: CGFloat

    func makeUIView(context: Context) -> RingView {
        RingView()
    }

    func updateUIView(_ view: RingView, context: Context) {
        view.update(period: period, color: color, lineWidth: lineWidth)
    }

    final class RingView: UIView {
        private let track = CAShapeLayer()
        private let arc = CAShapeLayer()
        private var period: UInt32 = 0
        private var observer: NSObjectProtocol?

        override init(frame: CGRect) {
            super.init(frame: frame)
            isUserInteractionEnabled = false
            backgroundColor = .clear
            for shape in [track, arc] {
                shape.fillColor = nil
                shape.lineCap = .round
                layer.addSublayer(shape)
            }
            track.strokeColor = UIColor(Palette.line).cgColor
            observer = NotificationCenter.default.addObserver(
                forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.restart() }
            }
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError() }

        deinit {
            if let observer { NotificationCenter.default.removeObserver(observer) }
        }

        func update(period: UInt32, color: UIColor, lineWidth: CGFloat) {
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            arc.strokeColor = color.cgColor
            track.lineWidth = lineWidth
            arc.lineWidth = lineWidth
            CATransaction.commit()
            if period != self.period {
                self.period = period
                restart()
            }
        }

        override func layoutSubviews() {
            super.layoutSubviews()
            let inset = arc.lineWidth / 2
            let radius = max(min(bounds.width, bounds.height) / 2 - inset, 0)
            let center = CGPoint(x: bounds.midX, y: bounds.midY)
            // From the top, clockwise.
            let path = UIBezierPath(arcCenter: center, radius: radius, startAngle: -.pi / 2, endAngle: .pi * 1.5, clockwise: true).cgPath
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            track.frame = bounds
            arc.frame = bounds
            track.path = path
            arc.path = path
            CATransaction.commit()
        }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            if window != nil { restart() }
        }

        /// One drain per period, forever, starting at the wall clock's position.
        private func restart() {
            arc.removeAnimation(forKey: "drain")
            guard period > 0, window != nil else { return }
            let length = Double(period)
            let elapsed = Date().timeIntervalSince1970.truncatingRemainder(dividingBy: length)
            let drain = CABasicAnimation(keyPath: "strokeEnd")
            drain.fromValue = 1
            drain.toValue = 0
            drain.duration = length
            drain.repeatCount = .infinity
            drain.beginTime = arc.convertTime(CACurrentMediaTime(), from: nil) - elapsed
            drain.isRemovedOnCompletion = false
            arc.add(drain, forKey: "drain")
        }
    }
}
