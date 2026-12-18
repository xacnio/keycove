import SwiftUI
import KeycoveCore

/// The app icon chosen in the settings, as the home screen shows it.
struct AppLogo: View {
    var size: CGFloat = 64

    var body: some View {
        Image(AppIcons.current().preview)
            .resizable()
            .scaledToFit()
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

/// A screen with a title and scrolling content, kept above the keyboard (Android's `FormScreen`).
struct SetupForm<Content: View>: View {
    let title: String
    private let content: Content

    init(title: String, @ViewBuilder content: () -> Content) {
        self.title = title
        self.content = content()
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) { content }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 20)
                .padding(.top, 8)
                .padding(.bottom, 32)
                .readableWidth()
        }
        .dismissesKeyboardOnScroll()
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .keycoveScreen()
    }
}

/// The Secret Key in a panel with a copy button; used after creating the vault and in the settings.
struct SecretKeyCard: View {
    let secretKey: String
    var showShare = true
    @Environment(\.look) private var look

    var body: some View {
        Panel {
            VStack(alignment: .leading, spacing: 12) {
                Text(secretKey)
                    .font(.geistMono(17))
                    .foregroundStyle(Palette.text)
                    .lineSpacing(6)
                    .textSelection(.enabled)
                    .privacySensitive()
                HStack(spacing: 18) {
                    Button {
                        Clipboard.copy(secretKey, secret: true)
                    } label: {
                        Label(L("copy"), systemImage: "doc.on.doc")
                            .font(.kcButton)
                            .foregroundStyle(look.accentText)
                    }
                    if showShare {
                        ShareButton(item: secretKey) {
                            Label(L("ios_share"), systemImage: "square.and.arrow.up")
                                .font(.kcButton)
                                .foregroundStyle(look.accentText)
                        }
                    }
                }
                .buttonStyle(.plain)
            }
            .padding(18)
        }
    }
}

private enum SetupStep: Hashable {
    case create
    case restore
}

/// First start: welcome, create a vault (and show its Secret Key once), or bring a vault from the
/// computer or Google Drive.
struct SetupFlow: View {
    @State private var path: [SetupStep] = []
    /// Set after creating: the Secret Key screen replaces the flow until it is confirmed.
    @State private var newSecretKey: String?

    var body: some View {
        if let key = newSecretKey {
            StackNavigation {
                SecretKeyScreen(secretKey: key) {
                    newSecretKey = nil
                    Session.shared.holdRefresh = false
                    Session.shared.refresh()
                }
            }
        } else {
            PathNavigation(path: $path) {
                WelcomeScreen(
                    onCreate: { path.append(.create) },
                    onRestore: { path.append(.restore) }
                )
            } destination: { step in
                switch step {
                case .create: CreateScreen { newSecretKey = $0 }
                case .restore: RestoreScreen()
                }
            }
        }
    }
}

private struct WelcomeScreen: View {
    let onCreate: () -> Void
    let onRestore: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            Spacer()
            AppLogo(size: 84)
            Text("Keycove")
                .font(.kcLargeTitle)
                .foregroundStyle(Palette.text).onBackdrop()
                .padding(.top, 24)
            Text(L("welcome_tagline"))
                .font(.kcBody)
                .foregroundStyle(Palette.onBackdropText).onBackdrop()
                .multilineTextAlignment(.center)
                .frame(maxWidth: 320)
                .padding(.top, 8)
            Spacer()
            Spacer()
            PrimaryButton(title: L("create_vault"), action: onCreate)
            QuietButton(L("have_keycove"), action: onRestore)
                .padding(.top, 6)
        }
        .padding(24)
        .readableWidth(520)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .hidesNavigationBar()
        .keycoveScreen()
    }
}

/// Where a setup form is: thin bars, the accent up to the current step, and "Step 2 of 3" under them.
struct SetupSteps: View {
    let current: Int
    let total: Int
    @Environment(\.look) private var look

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                ForEach(1...max(total, 1), id: \.self) { step in
                    Capsule()
                        .fill(step <= current ? look.accent : Color.white.opacity(0.18))
                        .frame(height: 4)
                }
            }
            Text(L("setup_step", current, total))
                .font(.kcCaption)
                .foregroundStyle(Palette.onBackdropText)
                .onBackdrop()
        }
        .padding(.bottom, 6)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(L("setup_step", current, total))
    }
}

extension View {
    /// The bar's back button goes a step back while there is one; on the first step it leaves the screen.
    func setupBack(step: Binding<Int>) -> some View {
        navigationBarBackButtonHidden(step.wrappedValue > 1)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    if step.wrappedValue > 1 {
                        Button {
                            withAnimation(.easeOut(duration: 0.2)) { step.wrappedValue -= 1 }
                        } label: {
                            Image(systemName: "chevron.left").font(.system(size: 17, weight: .semibold))
                        }
                        .accessibilityLabel(L("back"))
                    }
                }
            }
    }
}

/// A new vault, a step at a time: the master password with its strength, the same password again, then the Secret Key
/// (`SecretKeyScreen`, step 3).
private struct CreateScreen: View {
    let onCreated: (String) -> Void
    @EnvironmentObject private var session: Session
    @State private var step = 1
    @State private var password = ""
    @State private var again = ""
    @State private var busy = false
    @State private var error: String?

    private var tooShort: Bool { password.count < 8 }
    private var mismatch: Bool { !again.isEmpty && again != password }
    private var ready: Bool { !tooShort && again == password }

    var body: some View {
        SetupForm(title: L("create_vault")) {
            SetupSteps(current: step, total: 3)
            if step == 1 {
                Text(L("create_intro")).font(.kcCallout).foregroundStyle(Palette.onBackdropText).onBackdrop()
                KcField(label: L("master_password"), text: $password, secret: true, submitLabel: .next, onSubmit: next)
                if !password.isEmpty {
                    StrengthBar(level: Int(KeycoveCore.passwordStrength(password: password)))
                }
                Text(L(tooShort ? "password_min" : "password_note"))
                    .font(.kcCaption)
                    .foregroundStyle(Palette.onBackdropText).onBackdrop()
                PrimaryButton(title: L("setup_continue"), enabled: !tooShort, action: next)
            } else {
                Text(L("create_again_intro")).font(.kcCallout).foregroundStyle(Palette.onBackdropText).onBackdrop()
                KcField(
                    label: L("master_password_again"),
                    text: $again,
                    secret: true,
                    error: mismatch ? L("passwords_differ") : error,
                    submitLabel: .done,
                    onSubmit: create,
                    autofocus: true
                )
                PrimaryButton(title: L("create"), busy: busy, enabled: ready, action: create)
            }
        }
        .setupBack(step: $step)
        .onChangeCompat(of: password) { _, _ in error = nil }
    }

    private func next() {
        guard !tooShort else { return }
        withAnimation(.easeOut(duration: 0.2)) { step = 2 }
    }

    private func create() {
        guard ready, !busy else { return }
        busy = true
        let secret = Data(password.utf8)
        Task { @MainActor in
            do {
                let key = try await session.work { try KeycoveCore.createVault(password: secret) }
                Keys.saveSecretKey(key)
                // The vault is open now; keep the Secret Key screen up until it is confirmed.
                Session.shared.holdRefresh = true
                onCreated(key)
            } catch {
                self.error = describe(error)
                busy = false
            }
        }
    }
}

private struct SecretKeyScreen: View {
    let secretKey: String
    let onDone: () -> Void

    var body: some View {
        SetupForm(title: L("secret_key")) {
            SetupSteps(current: 3, total: 3)
            Text(L("secret_key_intro")).font(.kcCallout).foregroundStyle(Palette.onBackdropText).onBackdrop()
            SecretKeyCard(secretKey: secretKey)
            Text(L("secret_key_note")).font(.kcCaption).foregroundStyle(Palette.onBackdropText).onBackdrop()
            PrimaryButton(title: L("saved_it"), action: onDone)
        }
        .navigationBarBackButtonHidden(true)
    }
}
