// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import UIKit

/// Watches the list under the floating bar: `away` turns true on scrolling down, false on scrolling up
/// and always at the top. Change `list` when the list is replaced (e.g. by a search).
struct BarScroll: UIViewRepresentable {
    let list: AnyHashable
    @Binding var away: Bool

    func makeUIView(context: Context) -> BarScrollView {
        BarScrollView()
    }

    func updateUIView(_ view: BarScrollView, context: Context) {
        let away = $away
        view.changed = { away.wrappedValue = $0 }
        if view.list != list {
            view.list = list
            view.findSoon()
        }
    }
}

/// Follows contentOffset via KVO, like `ScrollThumbView`, so scrolling itself never touches SwiftUI.
final class BarScrollView: UIView {
    var list: AnyHashable?
    var changed: ((Bool) -> Void)?

    private weak var scroll: UIScrollView?
    private var watches: [NSKeyValueObservation] = []
    private var attempts = 0
    private var away = false
    private var last: CGFloat = 0
    /// Distance in the current direction; the bar reacts after `slop`, not to a trembling finger.
    private var run: CGFloat = 0

    private static let slop: CGFloat = 12

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .clear
        isUserInteractionEnabled = false
        isAccessibilityElement = false
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window != nil {
            findSoon()
        } else {
            watches = []
            scroll = nil
            set(false)
        }
    }

    func findSoon() {
        attempts = 0
        DispatchQueue.main.async { [weak self] in self?.find() }
        // Once more when a replaced list has left the screen.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self] in self?.find() }
    }

    private func find() {
        guard window != nil else { return }
        guard let found = ScrollThumbView.scrollView(near: self) else {
            // The list view may appear a moment later.
            attempts += 1
            if attempts < 5 {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { [weak self] in self?.find() }
            }
            return
        }
        if found === scroll { return }
        scroll = found
        last = position(in: found)
        set(false)
        watches = [
            found.observe(\.contentOffset, options: []) { [weak self] _, _ in
                MainActor.assumeIsolated { self?.moved() }
            },
            found.observe(\.contentSize, options: []) { [weak self] _, _ in
                MainActor.assumeIsolated { self?.moved() }
            },
        ]
    }

    /// Distance from the top, without the bounce at either end: 0 there and in a list that fits.
    private func position(in scroll: UIScrollView) -> CGFloat {
        let insets = scroll.adjustedContentInset
        let end = scroll.contentSize.height + insets.top + insets.bottom - scroll.bounds.height
        return min(max(scroll.contentOffset.y + insets.top, 0), max(end, 0))
    }

    private func moved() {
        guard let scroll else { return }
        let now = position(in: scroll)
        let down = now - last
        last = now
        // VoiceOver keeps the bar.
        if now < 1 || UIAccessibility.isVoiceOverRunning {
            set(false)
            return
        }
        // Only by hand: rows measured late move the offset too.
        guard scroll.isTracking || scroll.isDecelerating || ScrollThumbView.anyDragging else { return }
        if down * run < 0 { run = 0 }
        run += down
        if run > Self.slop { set(true) } else if run < -Self.slop { set(false) }
    }

    private func set(_ next: Bool) {
        if !next || next != away { run = 0 }
        guard next != away else { return }
        away = next
        // The offset can change during a SwiftUI update, where setting state is not allowed.
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.changed?(self.away)
        }
    }
}
