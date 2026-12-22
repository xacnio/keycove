// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import UIKit
import SwiftUI
import KeycoveCore

private enum Style {
    static let background = Color(red: 0.051, green: 0.051, blue: 0.078)
    static let surface = Color(red: 0.086, green: 0.086, blue: 0.129)
    static let field = Color(red: 0.106, green: 0.106, blue: 0.153)
    static let line = Color(red: 0.157, green: 0.157, blue: 0.220)
    static let text = Color(red: 0.941, green: 0.941, blue: 0.961)
    static let dim = Color(red: 0.675, green: 0.675, blue: 0.753)
    static let mute = Color(red: 0.467, green: 0.467, blue: 0.557)
    static let accent = Color(red: 0.447, green: 0.384, blue: 1.0)
    static let danger = Color(red: 0.949, green: 0.333, blue: 0.353)
}

struct AutofillRoot: View {
    @ObservedObject var model: AutofillModel

    var body: some View {
        StackNavigation {
            Group {
                switch model.phase {
                case .starting: ProgressView().tint(Style.accent).frame(maxWidth: .infinity, maxHeight: .infinity)
                case .missing: Message(text: L("ios_autofill_vault_missing"))
                case .locked: AutofillLocked(model: model, heading: model.heading)
                case .unlocked:
                    if model.isRecord {
                        ProgressView().tint(Style.accent).frame(maxWidth: .infinity, maxHeight: .infinity)
                    } else {
                        AutofillList(model: model)
                    }
                }
            }
            .background(Style.background.ignoresSafeArea())
            .navigationTitle(model.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(L("cancel")) { model.dismiss() }
                }
            }
        }
        .preferredColorScheme(.dark)
        .tint(Style.accent)
        .alert(
            L("fill_ask_title"),
            isPresented: Binding(get: { model.doubted != nil }, set: { if !$0 { model.doubted = nil } }),
            presenting: model.doubted
        ) { doubted in
            Button(L("fill_ask_yes")) { model.fillAnyway(doubted.item) }
            Button(L("cancel"), role: .cancel) { model.doubted = nil }
        } message: { doubted in
            Text(verbatim: "\(doubted.item.title)\n\(model.address)\n\n\(doubted.why)")
        }
        .task { await model.start() }
    }
}

struct Message: View {
    let text: String

    var body: some View {
        Text(text)
            .font(.callout)
            .foregroundStyle(Style.dim)
            .multilineTextAlignment(.center)
            .padding(32)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// Also used by the save-password sheet, with its own `heading`.
struct AutofillLocked: View {
    @ObservedObject var model: AutofillModel
    var heading: String?

    var body: some View {
        // Full-height sheet: keep controls mid-way above the keyboard, within thumb reach.
        GeometryReader { space in
        ScrollView {
            VStack(spacing: 16) {
                AutofillLogo()
                    .padding(.bottom, 4)

                Text(heading ?? L("unlock_to_fill", model.place))
                    .font(.headline)
                    .foregroundStyle(Style.text)
                    .multilineTextAlignment(.center)

                if model.canUseBiometrics {
                    Button {
                        Task { await model.unlockWithBiometrics() }
                    } label: {
                        Label(L("ios_unlock_with", Biometry.name), systemImage: Biometry.symbol)
                            .font(.body.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 50)
                            .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Style.accent))
                            .foregroundStyle(.white)
                    }
                    .buttonStyle(.plain)
                    .disabled(model.busy)
                }

                if model.needsSecretKey {
                    Text(L("ios_unlock_secret_key_hint")).font(.footnote).foregroundStyle(Style.mute)
                    field(L("secret_key"), text: $model.secretKeyText, secure: false, mono: true)
                }
                field(L("master_password"), text: $model.password, secure: true, mono: false)
                    .submitLabel(.go)
                    .onSubmit { Task { await model.unlockWithPassword() } }

                if let error = model.error {
                    Text(error).font(.footnote).foregroundStyle(Style.danger).frame(maxWidth: .infinity, alignment: .leading)
                }

                Button {
                    Task { await model.unlockWithPassword() }
                } label: {
                    ZStack {
                        if model.busy { ProgressView().tint(.white) } else { Text(L("unlock")).font(.body.weight(.semibold)) }
                    }
                    .frame(maxWidth: .infinity, minHeight: 50)
                    .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(model.password.isEmpty ? Style.field : Style.accent))
                    .foregroundStyle(model.password.isEmpty ? Style.mute : .white)
                }
                .buttonStyle(.plain)
                .disabled(model.password.isEmpty || model.busy)
            }
            .padding(20)
            .frame(maxWidth: 520)
            .frame(maxWidth: .infinity, minHeight: space.size.height)
        }
        .bouncesOnlyWhenScrollable()
        }
    }

    @ViewBuilder
    private func field(_ label: String, text: Binding<String>, secure: Bool, mono: Bool) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(label).font(.caption).foregroundStyle(Style.mute)
            Group {
                if secure { SecureField("", text: text) } else { TextField("", text: text) }
            }
            .font(mono ? Font.system(.body, design: .monospaced) : Font.body)
            .foregroundStyle(Style.text)
            .textInputAutocapitalization(mono ? TextInputAutocapitalization.characters : TextInputAutocapitalization.never)
            .autocorrectionDisabled()
            .textContentType(secure ? UITextContentType.password : nil)
        }
        .padding(.horizontal, 14).padding(.vertical, 10)
        .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Style.field))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(Style.line, lineWidth: 1))
    }
}

private struct AutofillList: View {
    @ObservedObject var model: AutofillModel

    var body: some View {
        let items = model.shown
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                let passkeys = model.query.isEmpty ? model.passkeys : []
                if !passkeys.isEmpty {
                    SectionTitle(text: L("passkey_section"))
                    ForEach(passkeys, id: \.id) { passkey in
                        Button { model.choose(passkey) } label: { PasskeyRow(passkey: passkey) }.buttonStyle(.plain)
                        Rectangle().fill(Style.line).frame(height: 1).padding(.leading, 74)
                    }
                    if !model.everything.isEmpty { SectionTitle(text: L("passkey_passwords_section")) }
                }
                if model.everything.isEmpty {
                    if passkeys.isEmpty {
                        Message(text: model.emptyText)
                    }
                } else {
                    // Text for any field has no site, so no "nothing matched" hint.
                    if !model.hasMatches && model.query.isEmpty && !model.isInsert {
                        Text(L("no_match_here"))
                            .font(.footnote).foregroundStyle(Style.mute)
                            .padding(.horizontal, 20).padding(.vertical, 12)
                    }
                    ForEach(items, id: \.id) { item in
                        Button { model.choose(item) } label: { Row(item: item) }.buttonStyle(.plain)
                        Rectangle().fill(Style.line).frame(height: 1).padding(.leading, 74)
                    }
                }
            }
        }
        .searchable(text: $model.query, placement: .navigationBarDrawer(displayMode: .always), prompt: L("autofill_search"))
        // "AutoFill › Passwords": choose what goes into the field.
        .confirmationDialog(
            L("ios_insert_choose", model.textChoice?.title ?? ""),
            isPresented: Binding(get: { model.textChoice != nil }, set: { if !$0 { model.textChoice = nil } }),
            titleVisibility: .visible
        ) {
            if let choice = model.textChoice {
                ForEach(choice.options) { option in
                    Button(option.label) { model.put(option, from: choice.id) }
                }
            }
            Button(L("cancel"), role: .cancel) {}
        }
        .alert(L("ios_insert_nothing"), isPresented: $model.nothingToInsert) {
            Button(L("close"), role: .cancel) {}
        }
    }
}

private struct Row: View {
    let item: Item

    var body: some View {
        HStack(spacing: 14) {
            // Same tile as every app: the core's colour and letter (Item.tileColor, Item.initial).
            Text(item.initial ?? "?")
                .font(.headline)
                .foregroundStyle(.white)
                .frame(width: 42, height: 42)
                .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Self.color(item.tileColor)))
            VStack(alignment: .leading, spacing: 2) {
                Text(item.title).font(.body.weight(.medium)).foregroundStyle(Style.text).lineLimit(1)
                if !item.subtitle.isEmpty {
                    Text(item.subtitle).font(.footnote).foregroundStyle(Style.mute).lineLimit(1)
                }
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 20).padding(.vertical, 10)
        .contentShape(Rectangle())
    }

    private static func color(_ rgb: UInt32) -> Color {
        Color(.sRGB, red: Double((rgb >> 16) & 0xFF) / 255, green: Double((rgb >> 8) & 0xFF) / 255, blue: Double(rgb & 0xFF) / 255, opacity: 1)
    }
}

private struct SectionTitle: View {
    let text: String

    var body: some View {
        Text(text.uppercased())
            .font(.caption.weight(.semibold))
            .foregroundStyle(Style.mute)
            .padding(.horizontal, 20).padding(.top, 16).padding(.bottom, 6)
    }
}

private struct PasskeyRow: View {
    let passkey: PasskeyEntry

    var body: some View {
        HStack(spacing: 14) {
            Image(systemName: "person.badge.key.fill")
                .font(.headline)
                .foregroundStyle(Style.accent)
                .frame(width: 42, height: 42)
                .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Style.surface))
                .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(Style.line, lineWidth: 1))
            VStack(alignment: .leading, spacing: 2) {
                Text(passkey.userName.isEmpty ? passkey.displayName : passkey.userName)
                    .font(.body.weight(.medium)).foregroundStyle(Style.text).lineLimit(1)
                Text(L("passkey_entry_subtitle", passkey.rpId)).font(.footnote).foregroundStyle(Style.mute).lineLimit(1)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 20).padding(.vertical, 10)
        .contentShape(Rectangle())
    }
}

/// "Settings → Passwords → AutoFill → Keycove": nothing to configure.
struct AutofillConfiguration: View {
    let done: () -> Void

    var body: some View {
        VStack(spacing: 18) {
            Image(systemName: "checkmark.shield.fill").font(.system(size: 44)).foregroundStyle(Style.accent)
            Text(L("ios_autofill_note"))
                .font(.callout).foregroundStyle(Style.dim).multilineTextAlignment(.center)
            Button(L("close"), action: done)
                .font(.body.weight(.semibold))
                .padding(.horizontal, 28).padding(.vertical, 12)
                .background(Capsule().fill(Style.accent))
                .foregroundStyle(.white)
        }
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Style.background.ignoresSafeArea())
        .preferredColorScheme(.dark)
    }
}

/// The user's app icon, read from the containing app's asset catalog (Preview-<id>),
/// so the extension carries no copies.
struct AutofillLogo: View {
    var size: CGFloat = 64

    var body: some View {
        if let image = Self.image {
            Image(uiImage: image)
                .resizable()
                .scaledToFit()
                .frame(width: size, height: size)
                .accessibilityHidden(true)
        }
    }

    private static let image: UIImage? = {
        // …/Keycove.app/PlugIns/KeycoveAutofill.appex → …/Keycove.app
        let appURL = Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent()
        guard let app = Bundle(url: appURL) else { return nil }
        let id = Shared.defaults.string(forKey: "app_icon_id") ?? "violet"
        return UIImage(named: "Preview-\(id)", in: app, compatibleWith: nil)
            ?? UIImage(named: "Preview-violet", in: app, compatibleWith: nil)
    }()
}
