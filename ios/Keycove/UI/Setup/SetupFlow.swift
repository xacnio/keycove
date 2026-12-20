import SwiftUI
import UIKit
import KeycoveCore

/// Draws the Secret Key onto a plain dark card and returns it as an image, to save to Photos or Files.
func secretKeyImage(_ secretKey: String) -> UIImage {
    let width: CGFloat = 1080
    let margin: CGFloat = 72
    let monoFont = UIFont.monospacedSystemFont(ofSize: 58, weight: .bold)
    let labelFont = UIFont.systemFont(ofSize: 40, weight: .regular)
    // Wrap the key onto as many lines as it needs at this width, breaking on its dashes.
    let maxLineWidth = width - margin * 2
    let monoAttrs: [NSAttributedString.Key: Any] = [.font: monoFont]
    var lines: [String] = []
    var line = ""
    for chunk in secretKey.split(separator: "-", omittingEmptySubsequences: false).map(String.init) {
        let candidate = line.isEmpty ? chunk : "\(line)-\(chunk)"
        if !line.isEmpty, (candidate as NSString).size(withAttributes: monoAttrs).width > maxLineWidth {
            lines.append("\(line)-")
            line = chunk
        } else {
            line = candidate
        }
    }
    if !line.isEmpty { lines.append(line) }
    let lineHeight: CGFloat = 78
    let height = margin * 2 + 60 + CGFloat(lines.count) * lineHeight + 40
    let renderer = UIGraphicsImageRenderer(size: CGSize(width: width, height: height))
    return renderer.image { context in
        UIColor(red: 17 / 255, green: 18 / 255, blue: 24 / 255, alpha: 1).setFill()
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        ("Keycove · Secret Key" as NSString).draw(
            at: CGPoint(x: margin, y: margin),
            withAttributes: [.font: labelFont, .foregroundColor: UIColor(red: 150 / 255, green: 155 / 255, blue: 170 / 255, alpha: 1)]
        )
        var y = margin + 60
        for text in lines {
            (text as NSString).draw(at: CGPoint(x: margin, y: y), withAttributes: [.font: monoFont, .foregroundColor: UIColor.white])
            y += lineHeight
        }
    }
}

/// A share sheet over an image, so the person can "Save Image" to Photos or "Save to Files".
struct ImageShareSheet: UIViewControllerRepresentable {
    let image: UIImage
    let done: () -> Void

    func makeUIViewController(context: Context) -> UIActivityViewController {
        let controller = UIActivityViewController(activityItems: [image], applicationActivities: nil)
        controller.completionWithItemsHandler = { _, _, _, _ in done() }
        return controller
    }

    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}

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
    @State private var savingImage = false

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
                    Button {
                        savingImage = true
                    } label: {
                        Label(L("save_image"), systemImage: "photo")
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
        .sheet(isPresented: $savingImage) {
            ImageShareSheet(image: secretKeyImage(secretKey)) { savingImage = false }
                .ignoresSafeArea()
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
                    // The first vault on this iPhone: the "get ready" screen comes over it once it is open.
                    Onboarding.shared.vaultSetUp()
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
                case .create:
                    CreateScreen { key in
                        // A password-only vault has no Secret Key to show: it is open already, go straight in.
                        if let key {
                            newSecretKey = key
                        } else {
                            Onboarding.shared.vaultSetUp()
                            Session.shared.refresh()
                        }
                    }
                case .restore: RestoreScreen()
                }
            }
        }
    }
}

private struct WelcomeScreen: View {
    let onCreate: () -> Void
    let onRestore: () -> Void
    @ObservedObject private var profiles = ProfileList.shared

    var body: some View {
        VStack(spacing: 0) {
            // With more than one profile: which one is being set up.
            if profiles.several {
                ProfileBadge(profile: profiles.active, opens: false)
            }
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
            // A profile just added (or one whose vault was removed) can be left for the one before.
            if let back = profiles.setupBack {
                QuietButton(L("profile_cancel_setup", back.name), color: Palette.dim) {
                    Task { await profiles.cancelSetup() }
                }
            }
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
    /// The new vault's Secret Key, or nil for a password-only vault (nothing to show, already open).
    let onCreated: (String?) -> Void
    @EnvironmentObject private var session: Session
    @Environment(\.look) private var look
    @State private var step = 1
    @State private var password = ""
    @State private var again = ""
    @State private var busy = false
    @State private var error: String?
    /// Default to the strongest: a Secret Key plus the password. "Password only" is the opt-in.
    @State private var passwordOnly = false

    /// What the core's rules say of the password alone (at least 10 characters; with no Secret Key, the password is the
    /// whole defence, so at least a fair one too). Asked with itself as the confirmation: "don't match" waits for step 2.
    private var problem: PasswordProblemInfo? {
        let secret = Data(password.utf8)
        return KeycoveCore.checkNewMasterPassword(password: secret, confirm: secret, passwordOnly: passwordOnly)
    }
    private var blocked: Bool { problem != nil }
    /// The same rules with the password typed again: nil until something is typed, then the core's words if any.
    private var againProblem: String? {
        guard !again.isEmpty else { return nil }
        return KeycoveCore.checkNewMasterPassword(
            password: Data(password.utf8), confirm: Data(again.utf8), passwordOnly: passwordOnly
        )?.message
    }
    private var ready: Bool { !again.isEmpty && againProblem == nil }

    var body: some View {
        SetupForm(title: L("create_vault")) {
            SetupSteps(current: step, total: passwordOnly ? 2 : 3)
            if step == 1 {
                choiceRow(selected: !passwordOnly, title: L("vault_type_highest"), hint: L("vault_type_highest_hint")) {
                    passwordOnly = false
                    error = nil
                }
                choiceRow(selected: passwordOnly, title: L("vault_type_simple"), hint: L("vault_type_simple_hint")) {
                    passwordOnly = true
                    error = nil
                }
                Text(L(passwordOnly ? "create_intro_simple" : "create_intro"))
                    .font(.kcCallout).foregroundStyle(Palette.onBackdropText).onBackdrop()
                KcField(label: L("master_password"), text: $password, secret: true, submitLabel: .next, onSubmit: next)
                if !password.isEmpty {
                    StrengthBar(rating: KeycoveCore.passwordRating(password: password))
                }
                Text(problem?.message ?? L("password_note"))
                    .font(.kcCaption)
                    .foregroundStyle(Palette.onBackdropText).onBackdrop()
                PrimaryButton(title: L("setup_continue"), enabled: !blocked, action: next)
            } else {
                Text(L("create_again_intro")).font(.kcCallout).foregroundStyle(Palette.onBackdropText).onBackdrop()
                KcField(
                    label: L("master_password_again"),
                    text: $again,
                    secret: true,
                    error: againProblem ?? error,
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

    private func choiceRow(selected: Bool, title: String, hint: String, action: @escaping () -> Void) -> some View {
        let shape = RoundedRectangle(cornerRadius: fieldRadius, style: .continuous)
        return Button(action: action) {
            HStack(spacing: 12) {
                Image(systemName: selected ? "largecircle.fill.circle" : "circle")
                    .font(.system(size: 20))
                    .foregroundStyle(selected ? look.accentText : Palette.dim)
                    .frame(width: 28)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.geist(15, .medium)).foregroundStyle(Palette.text)
                    Text(hint).font(.kcCaption).foregroundStyle(Palette.dim)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(16)
            .glass(shape, tint: selected ? look.accent : nil)
            .overlay(shape.strokeBorder(selected ? look.accent : Color.clear, lineWidth: 1))
        }
        .buttonStyle(.plain)
    }

    private func next() {
        guard !blocked else { return }
        withAnimation(.easeOut(duration: 0.2)) { step = 2 }
    }

    private func create() {
        guard ready, !busy else { return }
        busy = true
        let secret = Data(password.utf8)
        Task { @MainActor in
            do {
                if passwordOnly {
                    try await session.work { try KeycoveCore.createVaultPasswordOnly(password: secret) }
                    onCreated(nil)
                } else {
                    let key = try await session.work { try KeycoveCore.createVault(password: secret) }
                    Keys.saveSecretKey(key)
                    // The vault is open now; keep the Secret Key screen up until it is confirmed.
                    Session.shared.holdRefresh = true
                    onCreated(key)
                }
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
    @Environment(\.look) private var look
    // Three confirmations: this key is critical, so a deliberate acknowledgement before the vault.
    @State private var confirmed = [false, false, false]

    private let checks = ["confirm_wrote_down", "confirm_no_recovery", "confirm_needed_elsewhere"]

    var body: some View {
        SetupForm(title: L("secret_key")) {
            SetupSteps(current: 3, total: 3)
            Text(L("secret_key_intro")).font(.kcCallout).foregroundStyle(Palette.onBackdropText).onBackdrop()
            SecretKeyCard(secretKey: secretKey)
            Text(L("secret_key_note")).font(.kcCaption).foregroundStyle(Palette.onBackdropText).onBackdrop()
            ForEach(Array(checks.enumerated()), id: \.offset) { index, key in
                confirmRow(checked: confirmed[index], text: L(key)) { confirmed[index].toggle() }
            }
            PrimaryButton(title: L("go_to_vault"), enabled: confirmed.allSatisfy { $0 }, action: onDone)
        }
        .navigationBarBackButtonHidden(true)
    }

    private func confirmRow(checked: Bool, text: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 12) {
                Image(systemName: checked ? "checkmark.square.fill" : "square")
                    .font(.system(size: 20))
                    .foregroundStyle(checked ? look.accentText : Palette.dim)
                    .frame(width: 28)
                Text(text).font(.kcCallout).foregroundStyle(Palette.text)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.vertical, 8)
        }
        .buttonStyle(.plain)
    }
}
