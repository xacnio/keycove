import SwiftUI
import AuthenticationServices
import KeycoveCore

/// The "get ready" screen's state. It comes once per install, right after the first vault is made or joined on this
/// iPhone, and again whenever Settings › General opens it. An install that already had a vault when the screen arrived
/// (an upgrade) never gets it by itself. The flags are the app's (App Group defaults), not a profile's.
@MainActor
final class Onboarding: ObservableObject {
    static let shared = Onboarding()

    /// A vault was set up and the screen has not been closed yet: it survives the app being quit.
    private static let pendingKey = "onboard_pending"
    /// The screen was offered once (or this install had a vault before it existed): it never comes by itself again.
    private static let seenKey = "onboard_seen"

    /// Whether the screen is up (shown over the open vault only, `RootView`).
    @Published private(set) var showing: Bool

    private var defaults: UserDefaults { Shared.defaults }

    /// First read by `RootView`, after `Session.start()` pointed the library at the vault.
    private init() {
        let defaults = Shared.defaults
        // An install from before this screen, with its vault already there: not a first run.
        if defaults.object(forKey: Self.seenKey) == nil, KeycoveCore.hasVault() {
            defaults.set(true, forKey: Self.seenKey)
        }
        showing = defaults.bool(forKey: Self.pendingKey)
    }

    /// A vault was just created or joined on this iPhone: the screen comes once it is open, if it never came before.
    func vaultSetUp() {
        guard !defaults.bool(forKey: Self.seenKey) else { return }
        defaults.set(true, forKey: Self.seenKey)
        defaults.set(true, forKey: Self.pendingKey)
        showing = true
    }

    /// Settings › General.
    func reopen() {
        showing = true
    }

    /// Done or Not now.
    func close() {
        defaults.set(false, forKey: Self.pendingKey)
        showing = false
    }

    /// The vault locked under the screen (a trip to the Settings app can take longer than the lock's delay), which takes
    /// it away: the first run's comes back after the unlock, one opened from Settings does not.
    func vaultLocked() {
        showing = defaults.bool(forKey: Self.pendingKey)
    }
}

// MARK: - The wizard

/// One page of the wizard. The feature pages count in "Step n of N"; the welcome and the summary do not.
private enum OnboardPage: Hashable {
    case welcome, autofill, notify, biometric, ready

    var isFeature: Bool {
        switch self {
        case .autofill, .notify, .biometric: return true
        case .welcome, .ready: return false
        }
    }
}

/// One line of what a feature does, with its symbol.
private struct BulletPoint {
    let symbol: String
    let text: String
}

/// After the first setup (and from Settings › General): a short wizard, one thing Keycove can do with the system's help per
/// page, each shown at work in a small drawing, with Turn on / Skip (or Next once it is on), and a summary at the end.
/// Nothing here is required: Not now closes it from any page. The pages are fixed when it opens; the buttons (and a swipe
/// from the left edge, for back) move between them. Read again whenever the app comes back, as the person comes back
/// from the Settings app: a feature turned on during its page's visit shows On and moves on by itself.
struct OnboardingScreen: View {
    let onClose: () -> Void

    @ObservedObject private var renewals = RenewalNotifications.shared
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.look) private var look

    @State private var pages: [OnboardPage]
    @State private var index = 0
    /// The way the last page change went, for the slide.
    @State private var forward = true
    /// The page whose Turn on was pressed during this visit: once it is on, the wizard moves on.
    @State private var armed: OnboardPage?
    @State private var autofillOn: Bool?
    /// The AutoFill steps, once Turn on opened the Settings app without going to the page itself (before iOS 17).
    @State private var autofillSteps = false
    @State private var biometricOn = Biometric.enabled

    private static let width: CGFloat = 560
    private static let biometrySymbol = Biometry.symbol
    private static let biometryName = Biometry.name

    init(onClose: @escaping () -> Void) {
        self.onClose = onClose
        var pages: [OnboardPage] = [.welcome, .autofill, .notify]
        // Offered only when the device has Face ID / Touch ID and it was off as the screen opened.
        if Biometry.available && !Biometric.enabled { pages.append(.biometric) }
        pages.append(.ready)
        _pages = State(initialValue: pages)
    }

    private var page: OnboardPage { pages[index] }
    private var features: [OnboardPage] { pages.filter(\.isFeature) }

    var body: some View {
        GeometryReader { geo in
            ZStack {
                pageView(page, size: geo.size)
                    .id(page)
                    .transition(pageTransition)
            }
            .frame(width: geo.size.width, height: geo.size.height)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .keycoveScreen()
        .simultaneousGesture(edgeSwipe)
        .task { await refresh() }
        .onChangeCompat(of: scenePhase) { _, phase in
            if phase == .active { Task { await refresh() } }
        }
        .onChangeCompat(of: armedOn) { _, on in
            if on { advanceSoon() }
        }
    }

    @ViewBuilder
    private func pageView(_ page: OnboardPage, size: CGSize) -> some View {
        switch page {
        case .welcome: welcomePage(size)
        case .ready: readyPage
        case .autofill, .notify, .biometric: featurePage(page, size: size)
        }
    }

    // MARK: Moving between pages

    private var pageTransition: AnyTransition {
        if reduceMotion { return .opacity }
        return .asymmetric(
            insertion: .move(edge: forward ? .trailing : .leading),
            removal: .move(edge: forward ? .leading : .trailing)
        )
    }

    private func next() {
        go(to: index + 1)
    }

    /// The previous page; on the welcome page it closes (as Not now).
    private func back() {
        if index == 0 { onClose() } else { go(to: index - 1) }
    }

    private func go(to target: Int) {
        guard pages.indices.contains(target), target != index else { return }
        armed = nil
        forward = target > index
        // The page going away takes its slide from this update (the new direction); the move itself comes in the next.
        DispatchQueue.main.async {
            withAnimation(.easeInOut(duration: 0.32)) { index = target }
        }
    }

    /// A swipe from the left edge goes back, as the system's back would on a pushed screen.
    private var edgeSwipe: some Gesture {
        DragGesture(minimumDistance: 20)
            .onEnded { value in
                guard value.startLocation.x < 28,
                      value.translation.width > 70,
                      abs(value.translation.height) < value.translation.width else { return }
                back()
            }
    }

    /// The page in view was turned on during this visit.
    private var armedOn: Bool {
        guard let armed, page == armed else { return false }
        return isOn(armed) == true
    }

    /// Shows the On state for a moment, then the next page (unless the person moved on already).
    private func advanceSoon() {
        let from = index
        Task {
            try? await Task.sleep(nanoseconds: 800_000_000)
            guard index == from else { return }
            go(to: from + 1)
        }
    }

    // MARK: Welcome

    private func welcomePage(_ size: CGSize) -> some View {
        VStack(spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    AppLogo(size: 72)
                    Text(L("onboard_welcome_title"))
                        .font(.kcLargeTitle)
                        .foregroundStyle(Palette.text).onBackdrop()
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.top, 20)
                    Text(L("onboard_welcome_text"))
                        .font(.kcBody)
                        .foregroundStyle(Palette.onBackdropText).onBackdrop()
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.top, 6)
                    stepPreview.padding(.top, 28)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 20)
                .padding(.top, max(32, size.height * 0.1))
                .padding(.bottom, 16)
                .readableWidth(Self.width)
            }
            .bouncesOnlyWhenScrollable()
            bottomBar {
                PrimaryButton(title: L("onboard_start")) { next() }
                QuietButton(L("onboard_not_now"), color: Palette.dim, action: onClose)
            }
        }
    }

    /// The coming steps in a row: each one's symbol and name.
    private var stepPreview: some View {
        HStack(alignment: .top, spacing: 10) {
            ForEach(Array(features.enumerated()), id: \.element) { number, feature in
                VStack(spacing: 8) {
                    FeatureIcon(symbol: symbol(feature), tint: tint(feature), size: 44)
                    Text(shortName(feature))
                        .font(.kcCaption)
                        .foregroundStyle(Palette.text)
                        .multilineTextAlignment(.center)
                        .lineLimit(2)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .padding(.horizontal, 6)
                .padding(.vertical, 14)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .overlay(alignment: .topLeading) {
                    Text(verbatim: "\(number + 1)")
                        .font(.geistMono(11))
                        .foregroundStyle(Palette.mute)
                        .padding(8)
                        .accessibilityHidden(true)
                }
                .glass(RoundedRectangle(cornerRadius: cardRadius, style: .continuous))
            }
        }
        .fixedSize(horizontal: false, vertical: true)
    }

    // MARK: A feature's page

    private func featurePage(_ page: OnboardPage, size: CGSize) -> some View {
        let on = isOn(page)
        // About 40% of the screen, less on a short one; never wider than the column.
        let stageHeight = min(max(size.height * 0.36, 160), 320)
        let stageWidth = min(size.width, Self.width) - 40
        return VStack(spacing: 0) {
            topBar(page)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    illustration(page, height: stageHeight, width: stageWidth)
                    titleRow(page, on: on).padding(.top, 16)
                    details(page, on: on).padding(.top, 14)
                }
                .padding(.horizontal, 20)
                .padding(.bottom, 16)
                .readableWidth(Self.width)
            }
            .bouncesOnlyWhenScrollable()
            bottomBar {
                if on == true {
                    PrimaryButton(title: L("onboard_next")) { next() }
                } else {
                    PrimaryButton(title: L("onboard_turn_on"), busy: on == nil) { turnOn(page) }
                }
                // Kept in place (hidden) once on, so the buttons don't jump.
                QuietButton(L("onboard_skip"), color: Palette.dim) { next() }
                    .opacity(on == true ? 0 : 1)
                    .allowsHitTesting(on != true)
                    .accessibilityHidden(on == true)
            }
        }
    }

    /// Back, the step's progress, Not now (not on the summary, which has Done).
    private func topBar(_ page: OnboardPage) -> some View {
        let step = features.firstIndex(of: page).map { $0 + 1 }
        let total = features.count
        return ZStack {
            HStack(spacing: 0) {
                Button(action: back) {
                    Image(systemName: "chevron.left")
                        .font(.system(size: 18, weight: .semibold))
                        .foregroundStyle(Palette.text)
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(L("back"))
                Spacer(minLength: 0)
                if page != .ready {
                    QuietButton(L("onboard_not_now"), color: Palette.dim, action: onClose)
                }
            }
            StepProgress(lit: step ?? total, total: total, label: step.map { L("onboard_step", $0, total) })
        }
        .padding(.horizontal, 10)
        .padding(.top, 4)
        .frame(height: 56)
        .readableWidth(Self.width)
    }

    @ViewBuilder
    private func illustration(_ page: OnboardPage, height: CGFloat, width: CGFloat) -> some View {
        switch page {
        case .autofill:
            DemoStage(height: height, width: width, design: AutofillDemo.size) { AutofillDemo() }
        case .notify:
            DemoStage(height: height, width: width, design: NotifyDemo.size) { NotifyDemo() }
        case .biometric:
            DemoStage(height: height, width: width, design: BiometricDemo.size) {
                BiometricDemo(symbol: Self.biometrySymbol)
            }
        case .welcome, .ready:
            EmptyView()
        }
    }

    private func titleRow(_ page: OnboardPage, on: Bool?) -> some View {
        HStack(alignment: .center, spacing: 12) {
            Text(title(page))
                .font(.geist(26, .bold, relativeTo: .title))
                .foregroundStyle(Palette.text).onBackdrop()
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
            if on == true {
                OnBadge().transition(.scale.combined(with: .opacity))
            }
        }
        .animation(.spring(response: 0.35, dampingFraction: 0.7), value: on)
    }

    /// What it does, in a few lines; for AutoFill after its Settings page opened (before iOS 17), the steps instead.
    @ViewBuilder
    private func details(_ page: OnboardPage, on: Bool?) -> some View {
        if page == .autofill && autofillSteps && on != true {
            autofillStepsPanel
        } else {
            Panel {
                VStack(alignment: .leading, spacing: 14) {
                    ForEach(points(page), id: \.text) { point in
                        BulletRow(symbol: point.symbol, tint: tint(page), text: point.text)
                    }
                    if page == .notify && renewals.denied && on != true {
                        Note(text: L("ios_renewal_denied_text"), color: Palette.warn)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .padding(16)
            }
        }
    }

    private var autofillStepsPanel: some View {
        let steps = [L("ios_autofill_step_1"), L("ios_autofill_step_2"), L("ios_autofill_step_3")]
        return Panel {
            VStack(alignment: .leading, spacing: 12) {
                Text(L("ios_autofill_steps_title"))
                    .font(.kcBodyMedium)
                    .foregroundStyle(Palette.text)
                ForEach(Array(steps.enumerated()), id: \.offset) { number, step in
                    HStack(alignment: .top, spacing: 12) {
                        Text(verbatim: "\(number + 1)")
                            .font(.geistMono(12))
                            .foregroundStyle(look.accentText)
                            .frame(width: 24, height: 24)
                            .background(Circle().fill(look.accent.opacity(0.16)))
                        Text(step)
                            .font(.kcCaption)
                            .foregroundStyle(Palette.dim)
                            .fixedSize(horizontal: false, vertical: true)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            }
            .padding(16)
        }
    }

    private func turnOn(_ page: OnboardPage) {
        armed = page
        switch page {
        case .autofill: setUpAutofill()
        case .notify: setUpNotifications()
        case .biometric:
            // The Security settings' switch, turned on.
            Biometric.enabled = true
            biometricOn = true
        case .welcome, .ready: break
        }
    }

    // MARK: Ready

    private var readyPage: some View {
        VStack(spacing: 0) {
            topBar(.ready)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    Image(systemName: "checkmark.seal.fill")
                        .font(.system(size: 34, weight: .semibold))
                        .foregroundStyle(Palette.success)
                        .frame(width: 72, height: 72)
                        .background(Circle().fill(Palette.success.opacity(0.16)))
                        .accessibilityHidden(true)
                        .padding(.top, 12)
                    Text(L("onboard_ready_title"))
                        .font(.kcLargeTitle)
                        .foregroundStyle(Palette.text).onBackdrop()
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.top, 18)
                    Text(L("onboard_ready_text"))
                        .font(.kcBody)
                        .foregroundStyle(Palette.onBackdropText).onBackdrop()
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.top, 6)
                    Panel {
                        ForEach(Array(features.enumerated()), id: \.element) { number, feature in
                            if number > 0 { RowDivider() }
                            summaryRow(feature)
                        }
                    }
                    .padding(.top, 24)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 20)
                .padding(.bottom, 16)
                .readableWidth(Self.width)
            }
            .bouncesOnlyWhenScrollable()
            bottomBar {
                PrimaryButton(title: L("onboard_done"), action: onClose)
            }
        }
    }

    /// A feature, On in green or Off dimmed; an Off one goes back to its page.
    private func summaryRow(_ feature: OnboardPage) -> some View {
        let on = isOn(feature)
        return Button {
            if on == false, let target = pages.firstIndex(of: feature) { go(to: target) }
        } label: {
            HStack(spacing: 14) {
                FeatureIcon(symbol: symbol(feature), tint: on == false ? Palette.mute : tint(feature), size: 36)
                Text(title(feature))
                    .font(.kcBodyMedium)
                    .foregroundStyle(on == false ? Palette.dim : Palette.text)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if let on {
                    if on {
                        HStack(spacing: 5) {
                            Image(systemName: "checkmark.circle.fill")
                            Text(L("onboard_on")).lineLimit(1)
                        }
                        .font(.geist(14, .semibold))
                        .foregroundStyle(Palette.success)
                        .fixedSize()
                    } else {
                        HStack(spacing: 4) {
                            Text(L("onboard_off")).lineLimit(1)
                            Image(systemName: "chevron.right").font(.system(size: 12, weight: .semibold))
                        }
                        .font(.geist(14, .medium))
                        .foregroundStyle(Palette.mute)
                        .fixedSize()
                    }
                } else {
                    ProgressView()
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 14)
            .contentShape(Rectangle())
            .accessibilityElement(children: .combine)
        }
        .buttonStyle(.plain)
        .allowsHitTesting(on == false)
    }

    // MARK: Parts

    private func bottomBar<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        VStack(spacing: 4) { content() }
            .padding(.horizontal, 20)
            .padding(.top, 8)
            .padding(.bottom, 8)
            .readableWidth(Self.width)
    }

    private func isOn(_ page: OnboardPage) -> Bool? {
        switch page {
        case .autofill: return autofillOn
        case .notify: return notifyOn
        case .biometric: return biometricOn
        case .welcome, .ready: return true
        }
    }

    private func symbol(_ page: OnboardPage) -> String {
        switch page {
        case .autofill: return "key.fill"
        case .notify: return "bell.badge.fill"
        case .biometric: return Self.biometrySymbol
        case .welcome, .ready: return "checkmark"
        }
    }

    private func tint(_ page: OnboardPage) -> Color {
        switch page {
        case .autofill: return PrefHue.autofill
        case .notify: return PrefHue.tools
        case .biometric, .welcome, .ready: return PrefHue.security
        }
    }

    private func title(_ page: OnboardPage) -> String {
        switch page {
        case .autofill: return L("onboard_autofill_title")
        case .notify: return L("onboard_notify_title")
        case .biometric: return L("ios_onboard_biometric_title", Self.biometryName)
        case .welcome, .ready: return ""
        }
    }

    /// The welcome page's preview: Face ID / Touch ID by its name alone.
    private func shortName(_ page: OnboardPage) -> String {
        page == .biometric ? Self.biometryName : title(page)
    }

    private func points(_ page: OnboardPage) -> [BulletPoint] {
        switch page {
        case .autofill:
            return [
                BulletPoint(symbol: "keyboard", text: L("ios_onboard_autofill_point_1")),
                BulletPoint(symbol: "person.crop.circle.badge.checkmark", text: L("ios_onboard_autofill_point_2")),
                BulletPoint(symbol: "hand.tap.fill", text: L("ios_onboard_autofill_point_3")),
            ]
        case .notify:
            return [
                BulletPoint(symbol: "bell.badge.fill", text: L("onboard_notify_point_1")),
                BulletPoint(symbol: "hand.raised.fill", text: L("onboard_notify_point_2")),
            ]
        case .biometric:
            return [
                BulletPoint(symbol: Self.biometrySymbol, text: L("ios_onboard_biometric_point_1", Self.biometryName)),
                BulletPoint(symbol: "lock.shield.fill", text: L("ios_onboard_biometric_point_2")),
            ]
        case .welcome, .ready:
            return []
        }
    }

    // MARK: AutoFill

    /// iOS 18 asks in a system sheet; iOS 17 opens the Settings app right at the AutoFill providers; before, at Keycove's
    /// page, with the steps shown here (`AutofillSetup`).
    private func setUpAutofill() {
        Task {
            switch await AutofillSetup.turnOn() {
            case .on: autofillOn = true
            case .settingsOpened: break
            case .steps: autofillSteps = true
            }
        }
    }

    // MARK: Notifications

    /// On when the renewal notifications are on (for the profile in use) and the system lets them show; nil until read.
    private var notifyOn: Bool? {
        guard renewals.status != nil else { return nil }
        return renewals.enabled && renewals.allowed
    }

    /// Turns the setting on and asks the system (its prompt comes only the first time); once it said no, only its Settings
    /// can change that.
    private func setUpNotifications() {
        if renewals.denied {
            if !renewals.enabled { renewals.setEnabled(true) }
            prefOpenAppSettings()
        } else if !renewals.enabled {
            renewals.setEnabled(true)
        } else {
            renewals.allow()
        }
    }

    private func refresh() async {
        autofillOn = await prefAutofillEnabled()
        biometricOn = Biometric.enabled
        // One just allowed in the Settings app schedules at once.
        await renewals.recheck()
    }
}

// MARK: - Small parts

/// A feature's symbol on a soft tile of its colour.
private struct FeatureIcon: View {
    let symbol: String
    let tint: Color
    var size: CGFloat = 40

    var body: some View {
        Image(systemName: symbol)
            .font(.system(size: size * 0.42, weight: .semibold))
            .foregroundStyle(tint)
            .frame(width: size, height: size)
            .background(RoundedRectangle(cornerRadius: size * 0.28, style: .continuous).fill(tint.opacity(0.16)))
            .accessibilityHidden(true)
    }
}

private struct BulletRow: View {
    let symbol: String
    let tint: Color
    let text: String

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            FeatureIcon(symbol: symbol, tint: tint, size: 30)
            Text(text)
                .font(.kcCallout)
                .foregroundStyle(Palette.text)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.top, 5)
        }
    }
}

/// The green "On" next to a feature's name.
private struct OnBadge: View {
    var body: some View {
        HStack(spacing: 5) {
            Image(systemName: "checkmark.circle.fill")
            Text(L("onboard_on")).lineLimit(1)
        }
        .font(.geist(14, .semibold))
        .foregroundStyle(Palette.success)
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(Capsule().fill(Palette.success.opacity(0.16)))
        .fixedSize()
    }
}

/// A short bar per feature page, lit up to the one in view, and "Step n of N" under it.
private struct StepProgress: View {
    let lit: Int
    let total: Int
    let label: String?
    @Environment(\.look) private var look

    var body: some View {
        VStack(spacing: 6) {
            HStack(spacing: 5) {
                ForEach(0..<total, id: \.self) { segment in
                    Capsule()
                        .fill(segment < lit ? look.accent : Palette.ink(0.18))
                        .frame(width: 22, height: 4)
                }
            }
            if let label {
                Text(label)
                    .font(.kcLabel)
                    .foregroundStyle(Palette.dim)
                    .lineLimit(1)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label ?? "")
        .accessibilityHidden(label == nil)
    }
}

// MARK: - The drawings

/// A drawing's text: Geist at a fixed size, as the drawing is scaled as a whole (not with Dynamic Type).
private func demoFont(_ size: CGFloat, _ weight: Font.Weight = .regular) -> Font {
    let name: String
    switch weight {
    case .bold, .heavy, .black: name = "Geist-Bold"
    case .semibold: name = "Geist-SemiBold"
    case .medium: name = "Geist-Medium"
    default: name = "Geist-Regular"
    }
    return .custom(name, fixedSize: size)
}

/// Where a drawing sits: drawn at its own size, scaled to the room it gets, over a soft glow of the accent. Decorative
/// only: the page's title and lines say it all.
private struct DemoStage<Content: View>: View {
    let height: CGFloat
    let width: CGFloat
    let design: CGSize
    private let content: Content
    @Environment(\.look) private var look

    init(height: CGFloat, width: CGFloat, design: CGSize, @ViewBuilder content: () -> Content) {
        self.height = height
        self.width = width
        self.design = design
        self.content = content()
    }

    var body: some View {
        let scale = max(0.2, min(height / design.height, width / design.width, 1.3))
        ZStack {
            Circle()
                .fill(look.accent.opacity(ThemeFlag.light ? 0.16 : 0.26))
                .frame(width: height * 0.85, height: height * 0.85)
                .blur(radius: height * 0.16)
            content
                .frame(width: design.width, height: design.height)
                .scaleEffect(scale)
                .frame(width: design.width * scale, height: design.height * scale)
        }
        .frame(maxWidth: .infinity)
        .frame(height: height)
        .accessibilityHidden(true)
    }
}

/// AutoFill at work: a small phone with a sign-in form, Keycove's suggestion above the keyboard; it is tapped and the
/// form fills, over and over.
private struct AutofillDemo: View {
    static let size = CGSize(width: 210, height: 360)

    @Environment(\.look) private var look
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var pressed = false
    @State private var filled = false

    private var phone: RoundedRectangle { RoundedRectangle(cornerRadius: 30, style: .continuous) }

    var body: some View {
        VStack(spacing: 0) {
            form.padding(.horizontal, 14)
            Spacer(minLength: 0)
            suggestion
            keyboard
        }
        .frame(width: Self.size.width, height: Self.size.height)
        .background(phone.fill(Palette.surface))
        .clipShape(phone)
        .overlay(phone.strokeBorder(Palette.ink(0.22), lineWidth: 3))
        .shadow(color: Color.black.opacity(0.25), radius: 16, x: 0, y: 8)
        .task { await play() }
    }

    private var form: some View {
        VStack(alignment: .leading, spacing: 0) {
            Capsule()
                .fill(Palette.ink(0.22))
                .frame(width: 52, height: 6)
                .frame(maxWidth: .infinity)
                .padding(.top, 10)
            HStack(spacing: 4) {
                Image(systemName: "lock.fill").font(.system(size: 7, weight: .semibold))
                Text(verbatim: "example.com").font(demoFont(9, .medium))
            }
            .foregroundStyle(Palette.dim)
            .frame(maxWidth: .infinity)
            .frame(height: 22)
            .background(Capsule().fill(Palette.ink(0.08)))
            .padding(.top, 10)
            Text(L("ios_onboard_demo_sign_in"))
                .font(demoFont(16, .bold))
                .foregroundStyle(Palette.text)
                .lineLimit(1)
                .minimumScaleFactor(0.7)
                .padding(.top, 14)
            field(L("ios_onboard_demo_email"), value: filled ? "ada@example.com" : nil, focused: !filled)
                .padding(.top, 10)
            field(L("password"), value: filled ? "••••••••" : nil, focused: false)
                .padding(.top, 8)
            Text(L("ios_onboard_demo_sign_in"))
                .font(demoFont(9, .semibold))
                .foregroundStyle(Color.white)
                .lineLimit(1)
                .frame(maxWidth: .infinity)
                .frame(height: 24)
                .background(RoundedRectangle(cornerRadius: 7, style: .continuous).fill(look.accent.opacity(filled ? 1 : 0.4)))
                .padding(.top, 12)
        }
    }

    private func field(_ label: String, value: String?, focused: Bool) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(label)
                .font(demoFont(8, .medium))
                .foregroundStyle(Palette.mute)
                .lineLimit(1)
            HStack(spacing: 1) {
                if let value {
                    Text(value)
                        .font(demoFont(10, .medium))
                        .foregroundStyle(Palette.text)
                        .lineLimit(1)
                        .transition(.opacity)
                }
                if focused {
                    RoundedRectangle(cornerRadius: 1).fill(look.accent).frame(width: 1.5, height: 13)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 8)
            .frame(height: 26)
            .background(RoundedRectangle(cornerRadius: 7, style: .continuous).fill(Palette.field))
            .overlay(
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .strokeBorder(focused ? look.accent : Palette.line, lineWidth: focused ? 1.5 : 1)
            )
        }
    }

    /// The bar above the keyboard: Keycove's key and the login it offers.
    private var suggestion: some View {
        HStack(spacing: 7) {
            ZStack {
                Circle().fill(look.gradient)
                Image(systemName: "key.fill")
                    .font(.system(size: 8, weight: .bold))
                    .foregroundStyle(Color.white)
            }
            .frame(width: 18, height: 18)
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: "ada@example.com")
                    .font(demoFont(9.5, .semibold))
                    .foregroundStyle(Palette.text)
                    .lineLimit(1)
                Text(verbatim: "Keycove")
                    .font(demoFont(7.5, .medium))
                    .foregroundStyle(Palette.dim)
                    .lineLimit(1)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 4)
        .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(look.accent.opacity(pressed ? 0.34 : 0.16)))
        .scaleEffect(pressed ? 0.94 : 1)
        .frame(maxWidth: .infinity)
        .frame(height: 36)
        .background(Palette.ink(0.07))
    }

    private var keyboard: some View {
        VStack(spacing: 5) {
            keyRow(10)
            keyRow(9).padding(.horizontal, 9)
            keyRow(7).padding(.horizontal, 26)
            HStack(spacing: 4) {
                key.frame(width: 40)
                key
                key.frame(width: 40)
            }
        }
        .padding(.horizontal, 5)
        .padding(.top, 6)
        .padding(.bottom, 16)
        .background(Palette.ink(0.05))
    }

    private var key: some View {
        RoundedRectangle(cornerRadius: 3, style: .continuous)
            .fill(Palette.ink(0.16))
            .frame(height: 17)
    }

    private func keyRow(_ count: Int) -> some View {
        HStack(spacing: 4) {
            ForEach(0..<count, id: \.self) { _ in key }
        }
    }

    @MainActor
    private func play() async {
        guard !reduceMotion else { return }
        while !Task.isCancelled {
            try? await Task.sleep(nanoseconds: 1_400_000_000)
            withAnimation(.easeOut(duration: 0.15)) { pressed = true }
            try? await Task.sleep(nanoseconds: 220_000_000)
            withAnimation(.easeInOut(duration: 0.3)) {
                pressed = false
                filled = true
            }
            try? await Task.sleep(nanoseconds: 2_400_000_000)
            withAnimation(.easeInOut(duration: 0.3)) { filled = false }
        }
    }
}

/// A renewal reminder as it comes: Keycove's notification dropping in under the clock.
private struct NotifyDemo: View {
    static let size = CGSize(width: 290, height: 210)

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var shown = false

    private var cardShape: RoundedRectangle { RoundedRectangle(cornerRadius: 18, style: .continuous) }

    var body: some View {
        VStack(spacing: 14) {
            Text(verbatim: "9:41")
                .font(demoFont(52, .semibold))
                .foregroundStyle(Palette.text.opacity(0.9))
            ZStack(alignment: .top) {
                // An older one, stacked behind.
                cardShape
                    .fill(Palette.raised.opacity(0.55))
                    .frame(height: 60)
                    .padding(.horizontal, 14)
                    .offset(y: 12)
                card
                    .offset(y: shown ? 0 : -16)
                    .scaleEffect(shown ? 1 : 0.96)
                    .opacity(shown ? 1 : 0)
            }
        }
        .frame(width: Self.size.width, height: Self.size.height)
        .task { await play() }
    }

    private var card: some View {
        HStack(alignment: .center, spacing: 10) {
            AppLogo(size: 36)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(verbatim: "Keycove")
                        .font(demoFont(12, .semibold))
                        .foregroundStyle(Palette.text)
                    Spacer(minLength: 0)
                    Text(L("ios_onboard_demo_now"))
                        .font(demoFont(10))
                        .foregroundStyle(Palette.mute)
                }
                Text(L("onboard_demo_notify"))
                    .font(demoFont(11.5))
                    .foregroundStyle(Palette.text.opacity(0.9))
                    .lineLimit(2)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(12)
        .background(cardShape.fill(Palette.raised))
        .overlay(cardShape.strokeBorder(Palette.ink(0.10), lineWidth: 1))
        .shadow(color: Color.black.opacity(0.22), radius: 12, x: 0, y: 6)
    }

    @MainActor
    private func play() async {
        guard !reduceMotion else {
            shown = true
            return
        }
        while !Task.isCancelled {
            try? await Task.sleep(nanoseconds: 350_000_000)
            withAnimation(.spring(response: 0.5, dampingFraction: 0.75)) { shown = true }
            try? await Task.sleep(nanoseconds: 3_200_000_000)
            withAnimation(.easeIn(duration: 0.25)) { shown = false }
            try? await Task.sleep(nanoseconds: 500_000_000)
        }
    }
}

/// Face ID / Touch ID over the lock screen: the glyph looks, the lock opens, over and over.
private struct BiometricDemo: View {
    static let size = CGSize(width: 250, height: 230)

    let symbol: String
    @Environment(\.look) private var look
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var scanning = false
    @State private var unlocked = false

    private var shade: Color { unlocked ? Palette.success : look.accent }
    private var ink: Color { unlocked ? Palette.success : look.accentText }

    var body: some View {
        ZStack(alignment: .bottomTrailing) {
            lockCard
                .padding(.trailing, 40)
                .padding(.bottom, 30)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                .padding(.leading, 16)
                .padding(.top, 14)
            glyph
                .padding(.trailing, 8)
                .padding(.bottom, 4)
        }
        .frame(width: Self.size.width, height: Self.size.height)
        .task { await play() }
    }

    private var lockCard: some View {
        let shape = RoundedRectangle(cornerRadius: 22, style: .continuous)
        return VStack(spacing: 12) {
            Image(systemName: unlocked ? "lock.open.fill" : "lock.fill")
                .font(.system(size: 20, weight: .semibold))
                .foregroundStyle(ink)
                .frame(width: 46, height: 46)
                .background(Circle().fill(shade.opacity(0.16)))
            HStack(spacing: 6) {
                ForEach(0..<8, id: \.self) { _ in
                    Circle().fill(Palette.ink(0.4)).frame(width: 6, height: 6)
                }
            }
            .frame(maxWidth: .infinity)
            .frame(height: 30)
            .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Palette.field))
            .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(Palette.line, lineWidth: 1))
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(look.gradient)
                .frame(height: 28)
        }
        .padding(16)
        .frame(width: 180)
        .background(shape.fill(Palette.raised))
        .overlay(shape.strokeBorder(Palette.ink(0.10), lineWidth: 1))
        .shadow(color: Color.black.opacity(0.22), radius: 12, x: 0, y: 6)
    }

    private var glyph: some View {
        let shape = RoundedRectangle(cornerRadius: 24, style: .continuous)
        return Image(systemName: symbol)
            .font(.system(size: 46, weight: .light))
            .foregroundStyle(ink)
            .frame(width: 88, height: 88)
            .background(shape.fill(Palette.surface))
            .overlay(shape.strokeBorder(shade.opacity(0.5), lineWidth: 1.5))
            .shadow(color: Color.black.opacity(0.28), radius: 14, x: 0, y: 8)
            .scaleEffect(scanning ? 1.06 : 1)
    }

    @MainActor
    private func play() async {
        guard !reduceMotion else { return }
        while !Task.isCancelled {
            try? await Task.sleep(nanoseconds: 900_000_000)
            withAnimation(.easeInOut(duration: 0.35)) { scanning = true }
            try? await Task.sleep(nanoseconds: 450_000_000)
            withAnimation(.spring(response: 0.4, dampingFraction: 0.7)) {
                scanning = false
                unlocked = true
            }
            try? await Task.sleep(nanoseconds: 2_000_000_000)
            withAnimation(.easeInOut(duration: 0.3)) { unlocked = false }
        }
    }
}
