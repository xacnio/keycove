// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Combine
import SwiftUI
import UIKit

/// The privacy cover in a window of its own. Sheets, full-screen covers and alerts are drawn above the
/// root view, so an overlay there leaves them, and the Secret Key in one, visible to a recording and in
/// the app switcher.
@MainActor
final class PrivacyShield {
    static let shared = PrivacyShield()

    private var windows: [ObjectIdentifier: UIWindow] = [:]
    private var inactive: Set<ObjectIdentifier> = []
    private var watching: Set<AnyCancellable> = []

    private init() {}

    func start() {
        guard watching.isEmpty else { return }
        let center = NotificationCenter.default
        center.publisher(for: UIScene.willDeactivateNotification).sink { [weak self] note in
            guard let scene = note.object as? UIWindowScene else { return }
            MainActor.assumeIsolated {
                self?.inactive.insert(ObjectIdentifier(scene))
                self?.update()
            }
        }.store(in: &watching)
        center.publisher(for: UIScene.didActivateNotification).sink { [weak self] note in
            guard let scene = note.object as? UIWindowScene else { return }
            MainActor.assumeIsolated {
                self?.inactive.remove(ObjectIdentifier(scene))
                self?.update()
            }
        }.store(in: &watching)
        center.publisher(for: UIScene.didDisconnectNotification).sink { [weak self] note in
            guard let scene = note.object as? UIWindowScene else { return }
            MainActor.assumeIsolated {
                let id = ObjectIdentifier(scene)
                self?.inactive.remove(id)
                self?.windows.removeValue(forKey: id)?.isHidden = true
            }
        }.store(in: &watching)
        // Published before the value is set: read it on the next turn.
        ScreenCapture.shared.objectWillChange.receive(on: DispatchQueue.main).sink { [weak self] _ in
            MainActor.assumeIsolated { self?.update() }
        }.store(in: &watching)
        update()
    }

    private func update() {
        let captured = ScreenCapture.shared.covers
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
            let id = ObjectIdentifier(scene)
            if captured || inactive.contains(id) {
                let window = windows[id] ?? make(scene)
                windows[id] = window
                window.isHidden = false
            } else {
                // Let go, so the next one follows the theme and size of its time.
                windows.removeValue(forKey: id)?.isHidden = true
            }
        }
    }

    private func make(_ scene: UIWindowScene) -> UIWindow {
        let window = UIWindow(windowScene: scene)
        window.windowLevel = .alert + 1
        let controller = UIHostingController(rootView: PrivacyCover().ignoresSafeArea())
        controller.view.backgroundColor = .clear
        window.rootViewController = controller
        return window
    }
}
