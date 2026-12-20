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
        LegacyAppearance.apply()
        SearchFieldLook.apply()
        Session.shared.start()
        // The backdrop and its frost for the whole screen, drawn before the first screen asks.
        BackdropArt.shared.prepare(UIScreen.main.bounds.size)
    }

    var body: some Scene {
        WindowGroup {
            RootView()
                // Drawn again from the top when the theme changes: the fixed colours (`Palette`) are read as the views
                // are drawn. The router keeps where the person is.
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
                // In the app switcher, and while the system's own prompts are up, nothing of the vault shows.
                // Nor while the screen is recorded or mirrored, unless screen recording protection is off for now
                // (only ever with the vault open; the app switcher's cover always stays).
                .overlay { if phase != .active || capture.covers { PrivacyCover().ignoresSafeArea() } }
                .onOpenURL { url in quick.handle(url: url) }
                .onContinueUserActivity(CSSearchableItemActionType) { activity in
                    if let id = SpotlightIndex.itemID(of: activity) { quick.open(item: id) }
                }
                // A Control Center button's intent run inside the app leaves its place in the App Group.
                .onReceive(NotificationCenter.default.publisher(for: UserDefaults.didChangeNotification)) { _ in
                    quick.takeHandoff()
                }
                // The icon's menu follows the profiles (added, removed, renamed, switched): told as the list changes,
                // and once as it is first watched.
                .onReceive(ProfileList.shared.$all) { all in QuickActions.publishShortcutItems(profiles: all) }
                // A place asked by the icon's menu, a widget or Shortcuts: gone to once the vault is open (after the
                // stack has reset for the unlock).
                .onReceive(quick.$pending.combineLatest(session.$state)) { place, state in
                    guard place != nil, state == .unlocked else { return }
                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { quick.perform(with: router) }
                }
                .onChangeCompat(of: phase) { _, new in
                    switch new {
                    case .background:
                        session.didLeave()
                        // Ready for the next long press (and in the phone's language, if it changed).
                        QuickActions.publishShortcutItems()
                    case .active:
                        session.refresh()
                        quick.takeHandoff()
                    default:
                        break
                    }
                }
                // Any touch counts as use: the idle lock starts again.
                .background(TouchWatch { session.touch() })
                .onChangeCompat(of: session.state) { _, _ in router.popToRoot() }
                // Before the first frame back: a vault left too long locks before it can show.
                .onReceive(NotificationCenter.default.publisher(for: UIApplication.willEnterForegroundNotification)) { _ in
                    session.willReturn()
                }
        }
    }
}
