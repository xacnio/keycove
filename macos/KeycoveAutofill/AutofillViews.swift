import SwiftUI

/// The sheet the system shows when the person picks Keycove for a login field.
struct AutofillRoot: View {
    @ObservedObject var model: AutofillModel

    var body: some View {
        VStack(spacing: 0) {
            header
            Divider()
            content.frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .frame(minWidth: 380, idealWidth: 400, minHeight: 360, idealHeight: 440)
        .task { await model.start() }
    }

    private var header: some View {
        HStack(spacing: 10) {
            Image(nsImage: AppIcon.image).resizable().frame(width: 28, height: 28)
            VStack(alignment: .leading, spacing: 1) {
                Text(model.title).font(.headline)
                Text(model.site).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer()
            Button(L("mac_autofill_cancel"), action: model.cancel).keyboardShortcut(.cancelAction)
        }
        .padding(14)
    }

    @ViewBuilder private var content: some View {
        switch model.phase {
        case .connecting:
            ProgressView().controlSize(.small)
        case .notRunning:
            Message(symbol: "bolt.horizontal.circle", text: L("mac_autofill_not_running")) {
                Button(L("mac_autofill_open_keycove")) { Task { await model.openKeycove() } }
                    .keyboardShortcut(.defaultAction)
            }
        case .setup:
            Message(symbol: "lock.open", text: L("mac_autofill_setup")) {
                Button(L("mac_autofill_open_keycove")) { Task { await model.openKeycove() } }
            }
        case .locked(let typed):
            Locked(model: model, typed: typed)
        case .list:
            LoginList(model: model)
        case .confirmPasskey:
            SavePasskey(model: model)
        }
    }
}

private struct Message<Actions: View>: View {
    let symbol: String
    let text: String
    @ViewBuilder let actions: () -> Actions

    var body: some View {
        VStack(spacing: 14) {
            Image(systemName: symbol).font(.system(size: 30)).foregroundStyle(.secondary)
            Text(text).multilineTextAlignment(.center).foregroundStyle(.secondary).frame(maxWidth: 300)
            actions()
        }
        .padding(24)
    }
}

/// Keycove is locked: the master password here, or Keycove's own window (Touch ID, a missing Secret Key).
private struct Locked: View {
    @ObservedObject var model: AutofillModel
    let typed: Bool
    @State private var password = ""
    @FocusState private var focused: Bool

    var body: some View {
        VStack(spacing: 14) {
            Image(systemName: "lock.fill").font(.system(size: 28)).foregroundStyle(.secondary)
            Text(L("mac_autofill_locked")).font(.title3.weight(.semibold))
            if typed {
                SecureField(L("mac_autofill_password"), text: $password)
                    .textFieldStyle(.roundedBorder)
                    .frame(maxWidth: 280)
                    .focused($focused)
                    .onSubmit { Task { await model.unlock(password: password) } }
                if let problem = model.problem {
                    Text(problem).font(.callout).foregroundStyle(.red).multilineTextAlignment(.center).frame(maxWidth: 300)
                }
                HStack {
                    Button(L("mac_autofill_unlock_in_keycove")) { Task { await model.unlockInKeycove() } }
                    Button(L("mac_autofill_unlock")) { Task { await model.unlock(password: password) } }
                        .keyboardShortcut(.defaultAction)
                        .disabled(password.isEmpty || model.unlocking)
                }
            } else {
                Text(L("mac_autofill_unlock_there")).foregroundStyle(.secondary).multilineTextAlignment(.center).frame(maxWidth: 300)
                HStack {
                    Button(L("mac_autofill_unlock_in_keycove")) { Task { await model.unlockInKeycove() } }
                    Button(L("mac_autofill_try_again")) { Task { await model.start() } }.keyboardShortcut(.defaultAction)
                }
            }
        }
        .padding(24)
        .onAppear { focused = true }
    }
}

private struct LoginList: View {
    @ObservedObject var model: AutofillModel

    var body: some View {
        if model.entries.isEmpty {
            VStack(spacing: 10) {
                Text(model.problem ?? model.emptyText)
                    .foregroundStyle(.secondary).multilineTextAlignment(.center).frame(maxWidth: 300)
            }
            .padding(24)
        } else {
            List(model.entries) { entry in
                Button {
                    Task { await model.choose(entry) }
                } label: {
                    HStack(spacing: 10) {
                        Image(systemName: symbol(for: entry)).foregroundStyle(.secondary).frame(width: 22)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(entry.title).lineLimit(1)
                            Text(entry.detail).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                        }
                        Spacer()
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .padding(.vertical, 3)
            }
            .listStyle(.inset)
            if let problem = model.problem {
                Text(problem).font(.callout).foregroundStyle(.red).padding(8)
            }
        }
    }

    private func symbol(for entry: Entry) -> String {
        if entry.kind == .passkey { return "person.badge.key.fill" }
        if case .oneTimeCode = model.request { return "clock.badge.checkmark" }
        return "key.fill"
    }
}

/// A site asks to register a passkey: what it is for, and a button to make and keep it.
private struct SavePasskey: View {
    @ObservedObject var model: AutofillModel

    var body: some View {
        VStack(spacing: 14) {
            Image(systemName: "person.badge.key.fill").font(.system(size: 30)).foregroundStyle(.secondary)
            Text(L("mac_autofill_register_heading")).font(.title3.weight(.semibold))
            Text(L("mac_autofill_register_body", model.site, model.registeringUser.isEmpty ? model.site : model.registeringUser))
                .foregroundStyle(.secondary).multilineTextAlignment(.center).frame(maxWidth: 300)
            if let problem = model.problem {
                Text(problem).font(.callout).foregroundStyle(.red).multilineTextAlignment(.center).frame(maxWidth: 300)
            }
            Button(L("mac_autofill_register_save")) { Task { await model.savePasskey() } }
                .keyboardShortcut(.defaultAction)
                .disabled(model.working)
        }
        .padding(24)
    }
}

/// The app's icon, as Finder shows it.
enum AppIcon {
    static var image: NSImage {
        let app = Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        return NSWorkspace.shared.icon(forFile: app.path)
    }
}
