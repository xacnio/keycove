// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import Combine
import CoreSpotlight

@main
struct KeycoveApp: App {
    @StateObject private var session = Session.shared
    @StateObject private var look = Look.shared
    @StateObject private var router = Router()
    @StateObject private var quick = QuickActions.shared
    @StateObject private var capture = ScreenCapture.shared
    @UIApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate
    @Environment(\.scenePhase) private var phase

    init() {
        #if DEBUG
        // Store screenshots: empties the demo's own folder and settings before anything reads them.
        StoreDemo.reset()
        #endif
        LegacyAppearance.apply()
        SearchFieldLook.apply()
        Session.shared.start()
        BackdropArt.shared.prepare(UIScreen.main.bounds.size)
    }

    var body: some Scene {
        WindowGroup {
            RootView()
                // Redrawn on theme change: Palette colours are read at draw time. The router keeps its place.
                .id(look.light)
                .environmentObject(session)
                .environmentObject(look)
                .environmentObject(router)
                .environment(\.look, look.colors)
                .tint(look.colors.accent)
                .preferredColorScheme(look.preferredScheme)
                .background(SystemSchemeReader())
                .font(.kcBody)
                .modifier(ToastHost())
                // Store screenshots (debug builds started with -KeycoveStoreDemo); nothing otherwise.
                .modifier(StoreDemoHook(router: router, session: session))
                // App switcher, system prompts and screen capture (unless allowed) hide the vault.
                // PrivacyShield does the same above sheets and alerts.
                .overlay { if phase != .active || capture.covers { PrivacyCover().ignoresSafeArea() } }
                .onOpenURL { url in quick.handle(url: url) }
                .onContinueUserActivity(CSSearchableItemActionType) { activity in
                    if let id = SpotlightIndex.itemID(of: activity) { quick.open(item: id) }
                }
                // Control Center intents run in-process leave their place in the App Group.
                .onReceive(NotificationCenter.default.publisher(for: UserDefaults.didChangeNotification)) { _ in
                    quick.takeHandoff()
                }
                .onReceive(ProfileList.shared.$all) { all in QuickActions.publishShortcutItems(profiles: all) }
                // Deferred until the vault is open and the stack has reset after unlock.
                .onReceive(quick.$pending.combineLatest(session.$state, router.$unsaved)) { place, state, unsaved in
                    guard place != nil, state == .unlocked, !unsaved else { return }
                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { quick.perform(with: router) }
                }
                .onChangeCompat(of: phase) { _, new in
                    switch new {
                    case .background:
                        session.didLeave()
                        QuickActions.publishShortcutItems()
                    case .active:
                        session.refresh()
                        quick.takeHandoff()
                    default:
                        break
                    }
                }
                .background(TouchWatch { session.touch() })
                .onChangeCompat(of: session.state) { _, _ in router.popToRoot() }
                // Before the first frame: an expired vault locks before it can show.
                .onReceive(NotificationCenter.default.publisher(for: UIApplication.willEnterForegroundNotification)) { _ in
                    session.willReturn()
                }
        }
    }
}
