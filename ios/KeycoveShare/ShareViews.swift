import SwiftUI
import UIKit
import KeycoveCore

/// The few colours of the Share sheet (a plain dark look, in step with the app's and the AutoFill sheet's).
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
    static let success = Color(red: 0.239, green: 0.839, blue: 0.549)
}

struct ShareRoot: View {
    @ObservedObject var model: ShareModel

    var body: some View {
        NavigationStack {
            Group {
                switch model.phase {
                case .starting:
                    ProgressView().tint(Style.accent).frame(maxWidth: .infinity, maxHeight: .infinity)
                case .missing:
                    ShareMessage(text: L("ios_autofill_vault_missing"))
                case .locked:
                    ShareLocked(model: model)
                case .form:
                    ShareForm(model: model)
                case .saved:
                    ShareSaved(text: model.savedText)
                }
            }
            .background(Style.background.ignoresSafeArea())
            .navigationTitle(L("ios_share_title"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if model.phase != .saved {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(L("cancel")) { model.dismiss() }
                    }
                }
            }
        }
        .preferredColorScheme(.dark)
        .tint(Style.accent)
    }
}

private struct ShareMessage: View {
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

private struct ShareSaved: View {
    let text: String

    var body: some View {
        VStack(spacing: 14) {
            Image(systemName: "checkmark.circle.fill")
                .font(.system(size: 54))
                .foregroundStyle(Style.success)
            Text(text).font(.headline).foregroundStyle(Style.text)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

// MARK: - Unlock

private struct ShareLocked: View {
    @ObservedObject var model: ShareModel

    var body: some View {
        ScrollView {
            VStack(spacing: 16) {
                Text(L("ios_share_unlock_hint"))
                    .font(.headline)
                    .foregroundStyle(Style.text)
                    .multilineTextAlignment(.center)
                    .padding(.top, 24)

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
                    ShareField(label: L("secret_key"), text: $model.secretKeyText, mono: true, capitalization: .characters)
                }
                ShareField(label: L("master_password"), text: $model.unlockPassword, secure: true, submitLabel: .go) {
                    Task { await model.unlockWithPassword() }
                }

                if let error = model.error {
                    Text(error).font(.footnote).foregroundStyle(Style.danger).frame(maxWidth: .infinity, alignment: .leading)
                }

                let ready = !model.unlockPassword.isEmpty
                Button {
                    Task { await model.unlockWithPassword() }
                } label: {
                    ZStack {
                        if model.busy {
                            ProgressView().tint(.white)
                        } else {
                            Text(L("unlock")).font(.body.weight(.semibold))
                        }
                    }
                    .frame(maxWidth: .infinity, minHeight: 50)
                    .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(ready ? Style.accent : Style.field))
                    .foregroundStyle(ready ? Color.white : Style.mute)
                }
                .buttonStyle(.plain)
                .disabled(!ready || model.busy)
            }
            .padding(20)
        }
    }
}

// MARK: - The form

private struct ShareForm: View {
    @ObservedObject var model: ShareModel

    var body: some View {
        ScrollView {
            VStack(spacing: 14) {
                if let found = model.existing {
                    VStack(alignment: .leading, spacing: 8) {
                        Text(L("ios_share_exists", found.title))
                            .font(.footnote)
                            .foregroundStyle(Style.dim)
                        Toggle(L("ios_share_update"), isOn: $model.updateExisting)
                            .font(.body.weight(.medium))
                            .foregroundStyle(Style.text)
                    }
                    .padding(14)
                    .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Style.surface))
                    .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(Style.line, lineWidth: 1))
                }

                if !model.isUpdating {
                    ShareField(label: L("title"), text: $model.title, capitalization: .words)
                }
                ShareField(label: L("website"), text: $model.website, keyboard: .URL)
                    .onChange(of: model.website) { _, _ in model.refreshSameSite() }
                ShareField(label: L("username_or_email"), text: $model.username, keyboard: .emailAddress, contentType: .username)
                SharePasswordField(model: model)
                ShareField(label: L("notes"), text: $model.notes, multiline: true, capitalization: .sentences)

                if let error = model.error {
                    Text(error).font(.footnote).foregroundStyle(Style.danger).frame(maxWidth: .infinity, alignment: .leading)
                }

                Button {
                    model.save()
                } label: {
                    ZStack {
                        if model.busy {
                            ProgressView().tint(.white)
                        } else {
                            Text(model.isUpdating ? L("ios_share_update_button") : L("save")).font(.body.weight(.semibold))
                        }
                    }
                    .frame(maxWidth: .infinity, minHeight: 50)
                    .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(model.canSave ? Style.accent : Style.field))
                    .foregroundStyle(model.canSave ? Color.white : Style.mute)
                }
                .buttonStyle(.plain)
                .disabled(!model.canSave)
            }
            .padding(20)
        }
        .scrollDismissesKeyboard(.interactively)
    }
}

/// The password, masked until the eye is tapped, with a button that fills a generated one.
private struct SharePasswordField: View {
    @ObservedObject var model: ShareModel
    @State private var shown = false

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(L("password")).font(.caption).foregroundStyle(Style.mute)
            HStack(spacing: 10) {
                Group {
                    if shown {
                        TextField("", text: $model.password)
                    } else {
                        SecureField("", text: $model.password)
                    }
                }
                .font(Font.system(.body, design: .monospaced))
                .foregroundStyle(Style.text)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                Button {
                    model.generate()
                    shown = true
                } label: {
                    Image(systemName: "wand.and.stars").foregroundStyle(Style.accent)
                }
                .accessibilityLabel(L("generate"))
                Button {
                    shown.toggle()
                } label: {
                    Image(systemName: shown ? "eye.slash" : "eye").foregroundStyle(Style.dim)
                }
                .accessibilityLabel(L(shown ? "hide" : "show"))
            }
        }
        .padding(.horizontal, 14).padding(.vertical, 10)
        .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Style.field))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(Style.line, lineWidth: 1))
    }
}

/// A labelled text field in the sheet's look.
private struct ShareField: View {
    let label: String
    @Binding var text: String
    var secure = false
    var mono = false
    var multiline = false
    var keyboard: UIKeyboardType = .default
    var contentType: UITextContentType?
    var capitalization: TextInputAutocapitalization = .never
    var submitLabel: SubmitLabel = .next
    var onSubmit: (() -> Void)?

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(label).font(.caption).foregroundStyle(Style.mute)
            input
                .font(mono ? Font.system(.body, design: .monospaced) : Font.body)
                .foregroundStyle(Style.text)
                .keyboardType(keyboard)
                .textContentType(contentType)
                .textInputAutocapitalization(capitalization)
                .autocorrectionDisabled()
                .submitLabel(submitLabel)
                .onSubmit { onSubmit?() }
        }
        .padding(.horizontal, 14).padding(.vertical, 10)
        .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Style.field))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).stroke(Style.line, lineWidth: 1))
    }

    @ViewBuilder private var input: some View {
        if secure {
            SecureField("", text: $text)
        } else if multiline {
            TextField("", text: $text, axis: .vertical).lineLimit(2...6)
        } else {
            TextField("", text: $text)
        }
    }
}
