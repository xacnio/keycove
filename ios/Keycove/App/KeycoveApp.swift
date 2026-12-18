import SwiftUI

@main
struct KeycoveApp: App {
    @StateObject private var session = Session.shared
    @StateObject private var look = Look.shared
    @StateObject private var router = Router()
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
                .environmentObject(session)
                .environmentObject(look)
                .environmentObject(router)
                .environment(\.look, look.colors)
                .tint(look.colors.accent)
                .preferredColorScheme(.dark)
                .font(.kcBody)
                .modifier(ToastHost())
                // In the app switcher, and while the system's own prompts are up, nothing of the vault shows.
                .overlay { if phase != .active { PrivacyCover().ignoresSafeArea() } }
                .onChangeCompat(of: phase) { _, new in
                    switch new {
                    case .background:
                        session.didLeave()
                    case .active:
                        session.refresh()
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
