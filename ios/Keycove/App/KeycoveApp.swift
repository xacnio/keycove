import SwiftUI

@main
struct KeycoveApp: App {
    @StateObject private var session = Session.shared
    @StateObject private var look = Look.shared
    @StateObject private var router = Router()
    @Environment(\.scenePhase) private var phase

    init() {
        Session.shared.start()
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
                .onChange(of: phase) { _, new in
                    switch new {
                    case .background:
                        if session.lockWithScreen && session.state == .unlocked { session.lockNow() }
                    case .active:
                        session.refresh()
                    default:
                        break
                    }
                }
                // Any touch counts as use: the idle lock starts again.
                .simultaneousGesture(DragGesture(minimumDistance: 0).onEnded { _ in session.touch() })
                .onChange(of: session.state) { _, _ in router.popToRoot() }
        }
    }
}
