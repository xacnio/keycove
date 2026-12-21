// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import KeycoveCore

// App Store screenshots: see Shared/StoreDemo.swift. Debug builds only; a release build keeps just the
// empty `StoreDemoHook`.

#if DEBUG
extension StoreDemo {
    /// First thing at launch, before any setting is read: an empty folder and settings suite, with the
    /// choices the screenshots need (no onboarding, banner, Face ID, site icons or idle lock).
    static func reset() {
        guard active, let folder else { return }
        let files = FileManager.default
        try? files.removeItem(at: folder)
        try? files.createDirectory(at: folder, withIntermediateDirectories: true)
        let defaults = Shared.defaults
        defaults.removePersistentDomain(forName: defaultsSuite)
        defaults.set(true, forKey: "onboard_seen")
        defaults.set(false, forKey: "onboard_pending")
        defaults.set(true, forKey: "autofill_banner_dismissed")
        defaults.set(false, forKey: "biometric_unlock_enabled")
        defaults.set(false, forKey: "fetch_site_icons")
        defaults.set(0, forKey: "lock_minutes")
    }

    /// After `Shared.startVault()`: the sample vault, left open (locked again for the lock screen).
    static func seed() {
        guard let language else { return }
        do {
            try KeycoveCore.createSampleVault(language: language)
        } catch {
            print("Store demo: sample vault failed: \(error)")
        }
        if screen == "07-lock" { KeycoveCore.lock() }
    }

    /// Opens the screen asked for. On an iPad the home is the sidebar, so the vault shot fills the
    /// detail column with the item list.
    @MainActor
    static func open(router: Router, session: Session) {
        guard session.state == .unlocked else { return }
        switch screen {
        case "01-vault":
            if router.regular { router.open(.category(HomeCategory.all)) }
        case "02-item":
            if let item = session.all.first(where: { $0.title == "GitHub" }) {
                router.open(.detail(item.id))
            }
        case "03-generator":
            router.openTab(.generator)
        case "04-codes":
            router.open(.category(HomeCategory.codes))
        case "05-check":
            router.open(.audit)
        case "06-cards":
            router.open(.category(HomeCategory.kind("card")))
        default:
            break
        }
    }

    /// Identifier of the invisible marker the UI test waits for.
    static let readyMarker = "keycove-store-ready"
}

/// Opens the requested screen once the root is up, then shows the marker once it has settled.
struct StoreDemoHook: ViewModifier {
    let router: Router
    let session: Session

    @ViewBuilder func body(content: Content) -> some View {
        if StoreDemo.active {
            content.modifier(StoreDemoDriver(router: router, session: session))
        } else {
            content
        }
    }
}

private struct StoreDemoDriver: ViewModifier {
    let router: Router
    let session: Session

    @State private var started = false
    @State private var ready = false

    func body(content: Content) -> some View {
        content
            .overlay(alignment: .topLeading) {
                if ready {
                    Text(verbatim: "ready")
                        .font(.system(size: 1))
                        .foregroundColor(.clear)
                        .allowsHitTesting(false)
                        .accessibilityIdentifier(StoreDemo.readyMarker)
                }
            }
            .onAppear {
                guard !started else { return }
                started = true
                // The split view reports its width (Router.setRegular) on its own appear.
                DispatchQueue.main.asyncAfter(deadline: .now() + 1.0) {
                    StoreDemo.open(router: router, session: session)
                }
                // Push animation, item load, audit scan.
                DispatchQueue.main.asyncAfter(deadline: .now() + 3.0) {
                    ready = true
                }
            }
    }
}
#else
/// Release builds: nothing.
struct StoreDemoHook: ViewModifier {
    let router: Router
    let session: Session

    func body(content: Content) -> some View { content }
}
#endif
