import SwiftUI
import KeycoveCore

// Profiles on screen: the badge that says which vault is open, the menu that switches, the name sheet, and Settings ›
// Profiles. (Android's `profiles/`, the desktop's sidebar header.)

/// A profile's colour as a small dot.
struct ProfileDot: View {
    let color: UInt32
    var size: CGFloat = 10

    var body: some View {
        Circle()
            .fill(Color(rgb: color))
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

/// The profile in use, as a small capsule: its colour and name, and a hint that it opens the list when it does.
struct ProfileBadge: View {
    let profile: ProfileInfo
    var opens = true

    /// Shortened by hand: in the bar the badge takes its full size (`fixedSize`), so the text would not truncate itself.
    private var name: String {
        profile.name.count > 20 ? String(profile.name.prefix(19)) + "…" : profile.name
    }

    var body: some View {
        HStack(spacing: 6) {
            ProfileDot(color: profile.color)
            Text(name)
                .font(.geist(15, .semibold))
                .foregroundStyle(Palette.text)
                .lineLimit(1)
            if opens {
                Image(systemName: "chevron.up.chevron.down")
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(Palette.mute)
            }
        }
        .padding(.horizontal, 10).padding(.vertical, 5)
        .background(Capsule().fill(Color(rgb: profile.color).opacity(0.16)))
        .accessibilityElement(children: .combine)
    }
}

/// The profiles to switch to, as a menu over `face`: each by name, the one in use ticked, then what `extra` adds.
struct ProfileMenu<Face: View, Extra: View>: View {
    @ObservedObject private var profiles = ProfileList.shared
    private let extra: Extra
    private let face: Face

    init(@ViewBuilder extra: () -> Extra, @ViewBuilder face: () -> Face) {
        self.extra = extra()
        self.face = face()
    }

    var body: some View {
        Menu {
            ForEach(profiles.all, id: \.id) { profile in
                Button {
                    profiles.switchSoon(profile.id)
                } label: {
                    if profile.active {
                        Label(profile.name, systemImage: "checkmark")
                    } else {
                        Text(profile.name)
                    }
                }
            }
            extra
        } label: {
            face
        }
        .accessibilityLabel(L("profile_switch"))
        .accessibilityValue(profiles.active.name)
    }
}

/// Asks a profile's name: for a new one, or to rename one.
struct ProfileNameSheet: View {
    let title: String
    var start = ""
    let button: String
    /// Returns an error to show, or nil when done.
    let onSave: (String) -> String?
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var error: String?

    private var clean: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var ready: Bool { !clean.isEmpty && clean != start }

    var body: some View {
        StackNavigation {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    KcField(
                        label: L("profile_new_name"),
                        text: $name,
                        capitalization: .words,
                        error: error,
                        submitLabel: .done,
                        onSubmit: save,
                        autofocus: true
                    )
                    PrimaryButton(title: button, enabled: ready, action: save)
                }
                .padding(20)
            }
            .dismissesKeyboardOnScroll()
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(L("ios_close")) { dismiss() }
                }
            }
            .keycoveScreen()
        }
        .sheetLook([.medium, .large], background: Palette.background)
        .preferredColorScheme(Palette.scheme)
        .onAppear { if name.isEmpty { name = start } }
        .onChangeCompat(of: name) { _, _ in error = nil }
    }

    private func save() {
        guard ready else { return }
        if let failed = onSave(clean) {
            error = failed
        } else {
            dismiss()
        }
    }
}

/// Settings' quick switcher, shown with more than one profile: the profile in use, a tap away from the others.
struct ProfileSwitchRow: View {
    @ObservedObject private var profiles = ProfileList.shared
    @EnvironmentObject private var router: Router

    var body: some View {
        ProfileMenu {
            Divider()
            Button { router.push(.settingsPage("profiles")) } label: { Label(L("profiles"), systemImage: "person.2") }
        } face: {
            PrefRow(title: L("profile_switch"), value: profiles.active.name, symbol: "person.crop.circle", tint: PrefHue.app) {
                ProfileDot(color: profiles.active.color)
                Image(systemName: "chevron.up.chevron.down").font(.system(size: 12, weight: .semibold)).foregroundStyle(Palette.mute)
            }
        }
        .buttonStyle(.plain)
    }
}

/// Settings › Profiles: every profile (the one in use marked), adding one, and each one's name, colour and removal.
struct ProfilesSettingsPage: View {
    @ObservedObject private var profiles = ProfileList.shared
    @State private var adding = false
    /// The profile whose sheet is open.
    @State private var editing: String?

    var body: some View {
        PrefPage(title: L("profiles")) {
            PrefIntro(L("profiles_text"))
            PrefGroup {
                ForEach(Array(profiles.all.enumerated()), id: \.element.id) { index, profile in
                    if index > 0 { PrefDivider() }
                    row(profile)
                }
            }
            PrefGroup {
                PrefRow(title: L("profile_add"), symbol: "plus", tint: PrefHue.app, action: { adding = true })
            }
        }
        .onAppear { profiles.reload() }
        .sheet(isPresented: $adding) {
            ProfileNameSheet(title: L("profile_add"), button: L("profile_add")) { name in
                profiles.addAndOpen(name)
            }
        }
        .sheet(isPresented: Binding(get: { editing != nil }, set: { if !$0 { editing = nil } })) {
            if let editing { ProfileSheet(id: editing) }
        }
    }

    private func row(_ profile: ProfileInfo) -> some View {
        Button {
            editing = profile.id
        } label: {
            HStack(spacing: 12) {
                ProfileDot(color: profile.color, size: 14)
                    .frame(width: PrefSymbol.width, height: 28)
                Text(profile.name)
                    .font(PrefFont.title)
                    .foregroundStyle(Palette.text)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if profile.active {
                    Text(L("profile_active")).font(PrefFont.value).foregroundStyle(Palette.dim).lineLimit(1)
                }
                PrefChevron()
            }
            .padding(.horizontal, 14).padding(.vertical, 10)
            .frame(minHeight: 52)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

/// One profile: its name and colour, switching to it, and removing it (not the one in use, nor the first).
private struct ProfileSheet: View {
    let id: String
    @ObservedObject private var profiles = ProfileList.shared
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var error: String?
    @State private var confirmRemove = false

    private var profile: ProfileInfo? { profiles.all.first { $0.id == id } }
    private var clean: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        StackNavigation {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    if let profile { content(profile) }
                }
                .padding(20)
            }
            .dismissesKeyboardOnScroll()
            .navigationTitle(profile?.name ?? L("profile"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(L("ios_close")) { dismiss() }
                }
            }
            .keycoveScreen()
        }
        .sheetLook([.large], background: Palette.background)
        .preferredColorScheme(Palette.scheme)
        .onAppear { if name.isEmpty { name = profile?.name ?? "" } }
        .onChangeCompat(of: name) { _, _ in error = nil }
        .alert(L("profile_remove"), isPresented: $confirmRemove) {
            Button(L("remove"), role: .destructive, action: remove)
            Button(L("cancel"), role: .cancel) {}
        } message: {
            Text(L("profile_remove_text", profile?.name ?? ""))
        }
    }

    @ViewBuilder
    private func content(_ profile: ProfileInfo) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            SectionLabel(L("profile_rename"))
            KcField(
                label: L("profile_new_name"),
                text: $name,
                capitalization: .words,
                error: error,
                submitLabel: .done,
                onSubmit: rename
            )
            if !clean.isEmpty && clean != profile.name {
                PrimaryButton(title: L("save"), action: rename)
            }
        }
        VStack(alignment: .leading, spacing: 12) {
            SectionLabel(L("profile_color"))
            ItemFlow(spacing: 12, lineSpacing: 12) {
                ForEach(KeycoveCore.profileColors(), id: \.self) { color in
                    swatch(color, selected: color == profile.color)
                }
            }
        }
        if !profile.active {
            PrimaryButton(title: L("profile_switch_to", profile.name)) {
                dismiss()
                profiles.switchSoon(profile.id)
            }
        }
        PrefGroup(note: profiles.canRemove(profile) ? nil : L("profile_remove_blocked")) {
            PrefRow(
                title: L("profile_remove"),
                symbol: "trash",
                tint: Palette.danger,
                titleColor: Palette.danger,
                enabled: profiles.canRemove(profile),
                action: { confirmRemove = true }
            )
        }
    }

    private func swatch(_ color: UInt32, selected: Bool) -> some View {
        Button {
            profiles.setColor(id, color)
        } label: {
            ZStack {
                Circle().fill(Color(rgb: color)).frame(width: 34, height: 34)
                if selected {
                    Image(systemName: "checkmark").font(.system(size: 14, weight: .bold)).foregroundStyle(.white)
                }
            }
            .padding(3)
            .overlay(Circle().strokeBorder(selected ? Palette.text : Color.clear, lineWidth: 2))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(L("profile_color"))
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    private func rename() {
        guard !clean.isEmpty, clean != profile?.name else { return }
        error = profiles.rename(id, to: clean)
    }

    private func remove() {
        if let failed = profiles.remove(id) {
            Toaster.shared.show(failed)
        } else {
            dismiss()
        }
    }
}
