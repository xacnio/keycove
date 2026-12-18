import SwiftUI
import UIKit

// A thumb on the right edge of a long list, to grab and drag straight to any part of it (the system's scroll bar can be
// dragged only after holding it, which nobody knows). It shows while the list scrolls and fades once it rests.

extension View {
    /// A draggable thumb over the right edge of the list or scroll view this is put on; only for a list a few screens long.
    /// `token` changes when the list is replaced by another (a search), so the thumb finds the new one.
    func scrollThumb<Token: Hashable>(_ token: Token) -> some View {
        overlay(alignment: .trailing) {
            ScrollThumb(token: AnyHashable(token)).frame(width: 30)
        }
    }

    func scrollThumb() -> some View {
        scrollThumb(0)
    }
}

private struct ScrollThumb: UIViewRepresentable {
    let token: AnyHashable
    @Environment(\.look) private var look

    func makeUIView(context: Context) -> ScrollThumbView {
        ScrollThumbView()
    }

    func updateUIView(_ view: ScrollThumbView, context: Context) {
        view.accent = UIColor(look.accent)
        if view.token != token {
            view.token = token
            view.findSoon()
        }
    }
}

/// The thumb, all in UIKit: it follows the scroll view's offset by key-value observing, so scrolling asks nothing of
/// SwiftUI. Touches pass through everywhere but on the thumb while it shows.
final class ScrollThumbView: UIView {
    var token: AnyHashable?
    var accent: UIColor = .white {
        didSet { if dragging { knob.backgroundColor = accent } }
    }

    private weak var scroll: UIScrollView?
    private var watches: [NSKeyValueObservation] = []
    private let knob = UIView()
    private var shown = false
    private var dragging = false
    private var grab: CGFloat = 0
    private var hideTimer: Timer?
    private var attempts = 0
    /// Whether the list shown now had its thumb flashed when it opened.
    private var flashed = false
    private let feedback = UIImpactFeedbackGenerator(style: .light)

    private static let knobHeight: CGFloat = 52
    private static let restWidth: CGFloat = 6
    private static let dragWidth: CGFloat = 10
    /// A list this many screens long gets the thumb.
    private static let longScreens: CGFloat = 3
    private static let restColor = UIColor(white: 1, alpha: 0.55)

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .clear
        knob.backgroundColor = Self.restColor
        knob.layer.borderColor = UIColor(white: 0, alpha: 0.35).cgColor
        knob.layer.borderWidth = 0.5
        knob.alpha = 0
        knob.isUserInteractionEnabled = false
        addSubview(knob)
        let press = UILongPressGestureRecognizer(target: self, action: #selector(pressed(_:)))
        press.minimumPressDuration = 0
        press.cancelsTouchesInView = true
        addGestureRecognizer(press)
        isAccessibilityElement = false
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window != nil {
            attempts = 0
            findSoon()
        } else {
            unbind()
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        if !dragging { place() }
    }

    // MARK: Finding the list

    func findSoon() {
        DispatchQueue.main.async { [weak self] in self?.find() }
    }

    private func find() {
        guard window != nil else { return }
        guard let found = Self.scrollView(near: self) else {
            // The list's own view may come a moment later.
            attempts += 1
            if attempts < 5 {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { [weak self] in self?.find() }
            }
            return
        }
        if found === scroll { return }
        unbind()
        scroll = found
        flashed = false
        watches = [
            found.observe(\.contentOffset, options: []) { [weak self] _, _ in
                MainActor.assumeIsolated { self?.scrolled() }
            },
            found.observe(\.contentSize, options: []) { [weak self] _, _ in
                MainActor.assumeIsolated { self?.sized() }
            },
        ]
        sized()
    }

    private func unbind() {
        if dragging { endDrag(at: knob.frame.minY + grab) }
        watches = []
        hideTimer?.invalidate()
        if let scroll, !scroll.showsVerticalScrollIndicator { scroll.showsVerticalScrollIndicator = true }
        scroll = nil
        knob.alpha = 0
        shown = false
    }

    /// The largest vertical scroll view near this one: under the nearest view above it that has one, up to its screen.
    private static func scrollView(near view: UIView) -> UIScrollView? {
        var skip: UIView = view
        var level = view.superview
        while let current = level {
            var best: UIScrollView?
            var bestArea: CGFloat = 0
            func visit(_ candidate: UIView, depth: Int) {
                if candidate === skip || depth > 30 || candidate.isHidden { return }
                if let scroll = candidate as? UIScrollView {
                    let vertical = scroll is UITableView || scroll is UICollectionView || scroll.contentSize.width <= scroll.bounds.width + 1
                    if vertical && scroll.bounds.height >= 160 {
                        let area = scroll.bounds.width * scroll.bounds.height
                        if area > bestArea {
                            best = scroll
                            bestArea = area
                        }
                    }
                    // A scroll view inside a list's row is never the list.
                    return
                }
                for sub in candidate.subviews { visit(sub, depth: depth + 1) }
            }
            visit(current, depth: 0)
            if let best { return best }
            // Not past the screen: another column's list is not this one's.
            if current.next is UIViewController { return nil }
            skip = current
            level = current.superview
        }
        return nil
    }

    // MARK: Following the list

    private var isLong: Bool {
        guard let scroll, scroll.bounds.height > 0 else { return false }
        return scroll.contentSize.height > scroll.bounds.height * Self.longScreens
    }

    /// The offsets the list can rest at.
    private var range: (low: CGFloat, high: CGFloat) {
        guard let scroll else { return (0, 0) }
        let insets = scroll.adjustedContentInset
        let low = -insets.top
        return (low, max(low, scroll.contentSize.height + insets.bottom - scroll.bounds.height))
    }

    /// Where the thumb runs, in this view: the part of the list that isn't under a bar.
    private var track: CGRect? {
        guard let scroll else { return nil }
        let insets = scroll.adjustedContentInset
        let visible = CGRect(
            x: scroll.bounds.minX, y: scroll.bounds.minY + insets.top,
            width: scroll.bounds.width, height: scroll.bounds.height - insets.top - insets.bottom
        )
        let here = scroll.convert(visible, to: self)
        let top = max(here.minY, 0) + 6
        let bottom = min(here.maxY, bounds.height) - 6
        guard bottom - top > Self.knobHeight * 2 else { return nil }
        return CGRect(x: 0, y: top, width: bounds.width, height: bottom - top)
    }

    private func sized() {
        guard let scroll else { return }
        let long = isLong
        // The system's bar would be a second one.
        if scroll.showsVerticalScrollIndicator == long { scroll.showsVerticalScrollIndicator = !long }
        if !long {
            hide(animated: false)
        } else if !flashed && !shown && !dragging {
            // A long list shows its thumb for a moment when it opens, so it is found.
            flashed = true
            show()
            scheduleHide(after: 1.6)
        }
        if !dragging { place() }
    }

    private func scrolled() {
        guard !dragging else { return }
        guard isLong else { return }
        show()
        place()
        scheduleHide(after: 1.4)
    }

    private func place() {
        guard let scroll, let track, isLong else {
            knob.isHidden = true
            return
        }
        knob.isHidden = false
        let (low, high) = range
        let fraction = high > low ? min(max((scroll.contentOffset.y - low) / (high - low), 0), 1) : 0
        setKnob(y: track.minY + fraction * (track.height - Self.knobHeight))
    }

    private func setKnob(y: CGFloat) {
        let width = dragging ? Self.dragWidth : Self.restWidth
        knob.frame = CGRect(x: bounds.width - width - 3, y: y, width: width, height: Self.knobHeight)
        knob.layer.cornerRadius = width / 2
    }

    private func show() {
        guard !shown else { return }
        shown = true
        UIView.animate(withDuration: 0.18, delay: 0, options: [.beginFromCurrentState, .allowUserInteraction]) {
            self.knob.alpha = 1
        }
    }

    private func hide(animated: Bool) {
        hideTimer?.invalidate()
        guard shown else { return }
        shown = false
        if animated {
            UIView.animate(withDuration: 0.35, delay: 0, options: [.beginFromCurrentState, .allowUserInteraction]) {
                self.knob.alpha = 0
            }
        } else {
            knob.alpha = 0
        }
    }

    private func scheduleHide(after seconds: TimeInterval) {
        hideTimer?.invalidate()
        let timer = Timer(timeInterval: seconds, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, !self.dragging else { return }
                if let scroll = self.scroll, scroll.isDragging || scroll.isDecelerating {
                    self.scheduleHide(after: 0.6)
                } else {
                    self.hide(animated: true)
                }
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        hideTimer = timer
    }

    // MARK: Dragging

    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        guard shown, !knob.isHidden, isLong else { return nil }
        let area = CGRect(x: 0, y: knob.frame.minY - 16, width: bounds.width, height: knob.frame.height + 32)
        return area.contains(point) ? self : nil
    }

    @objc private func pressed(_ gesture: UILongPressGestureRecognizer) {
        let y = gesture.location(in: self).y
        switch gesture.state {
        case .began: beginDrag(at: y)
        case .changed: dragMoved(to: y)
        case .ended, .cancelled, .failed: endDrag(at: y)
        default: break
        }
    }

    // The thumb follows the finger on every touch, but the list moves at most once a frame (a display link applies the
    // newest position), and less often while the jump is long: each jump of a screen or more makes the list build a
    // screenful of new rows, which an older iPhone can't do many times a second. On release it lands exactly.

    /// While a thumb is dragged (the live codes hold their per-second redraw meanwhile).
    private(set) static var anyDragging = false
    private var link: CADisplayLink?
    /// The share of the list the finger asks for, not applied yet.
    private var pending: CGFloat?
    private var lastJump: CFTimeInterval = 0
    /// Long jumps at most this often.
    private static let jumpInterval: CFTimeInterval = 1.0 / 16

    func beginDrag(at y: CGFloat) {
        guard let scroll else { return }
        dragging = true
        Self.anyDragging = true
        hideTimer?.invalidate()
        // Stops a fling where it is.
        scroll.setContentOffset(scroll.contentOffset, animated: false)
        grab = min(max(y - knob.frame.minY, 0), Self.knobHeight)
        feedback.impactOccurred()
        UIView.animate(withDuration: 0.15) {
            self.knob.backgroundColor = self.accent
            self.setKnob(y: self.knob.frame.minY)
        }
        let link = CADisplayLink(target: DisplayLinkProxy(self), selector: #selector(DisplayLinkProxy.tick(_:)))
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    func dragMoved(to y: CGFloat) {
        guard dragging, let track else { return }
        let room = max(track.height - Self.knobHeight, 1)
        let fraction = min(max((y - grab - track.minY) / room, 0), 1)
        setKnob(y: track.minY + fraction * room)
        pending = fraction
    }

    func endDrag(at y: CGFloat) {
        guard dragging else { return }
        dragMoved(to: y)
        link?.invalidate()
        link = nil
        if let fraction = pending, let scroll {
            pending = nil
            var (low, high) = range
            scroll.setContentOffset(CGPoint(x: scroll.contentOffset.x, y: low + fraction * (high - low)), animated: false)
            if fraction >= 0.999 {
                // A long list measures its rows as they come: once there, its true end.
                scroll.layoutIfNeeded()
                (low, high) = range
                scroll.setContentOffset(CGPoint(x: scroll.contentOffset.x, y: high), animated: false)
            }
        }
        dragging = false
        Self.anyDragging = false
        UIView.animate(withDuration: 0.2) {
            self.knob.backgroundColor = Self.restColor
            self.place()
        }
        scheduleHide(after: 1.2)
    }

    fileprivate func applyPending(_ link: CADisplayLink) {
        guard let fraction = pending, let scroll else { return }
        let (low, high) = range
        let target = low + fraction * (high - low)
        let now = link.timestamp
        if abs(target - scroll.contentOffset.y) > scroll.bounds.height, now - lastJump < Self.jumpInterval { return }
        pending = nil
        lastJump = now
        scroll.setContentOffset(CGPoint(x: scroll.contentOffset.x, y: target), animated: false)
    }
}

/// Holds the thumb weakly, so its display link doesn't keep it alive.
private final class DisplayLinkProxy: NSObject {
    weak var thumb: ScrollThumbView?

    init(_ thumb: ScrollThumbView) {
        self.thumb = thumb
    }

    @objc func tick(_ link: CADisplayLink) {
        guard let thumb else {
            link.invalidate()
            return
        }
        thumb.applyPending(link)
    }
}
