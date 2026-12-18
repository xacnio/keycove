import SwiftUI
import UIKit
import KeycoveCore

// The editor's building blocks (Android's `EditorParts.kt`): the text field, custom fields, tags, app links.

/// The editor's text field: label above, value below, an eye for secrets, mono text, several lines, room for its own
/// buttons (`actions`) after the eye.
///
/// `value` is what the form stores. What the person sees and types can differ: `show` turns the stored value into the
/// shown text (a card number in groups) and `accept` turns typed text into the value to store, or nil to refuse it
/// (the field goes back to what it was).
struct EditField: View {
    let label: String
    let value: String
    var hint: String?
    var secret = false
    var mono = false
    var multiline = false
    var keyboard: UIKeyboardType = .default
    var capitalization: TextInputAutocapitalization = .never
    var error: String?
    var supporting: String?
    var show: (String) -> String = { $0 }
    var accept: (String, String) -> String? = { typed, _ in typed }
    var actions: AnyView?
    var onSubmit: (() -> Void)?
    let onChange: (String) -> Void

    @State private var text = ""
    @State private var shown = false
    @FocusState private var plainFocused: Bool
    @State private var secretFocused = false
    @Environment(\.look) private var look

    /// A secret is one UIKit field whose dots come and go (`SecretTextField`), so showing it never loses what was typed;
    /// a shown secret of several lines takes the growing field.
    private var usesSecretField: Bool { secret && (!multiline || !shown) }
    private var focused: Bool { usesSecretField ? secretFocused : plainFocused }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            VStack(alignment: .leading, spacing: 3) {
                Text(label).font(.kcCaption).foregroundStyle(focused ? look.accentText : Palette.dim)
                HStack(spacing: 4) {
                    input
                    if secret {
                        Button { shown.toggle() } label: {
                            Image(systemName: shown ? "eye.slash" : "eye")
                                .foregroundStyle(Palette.dim)
                                .frame(width: 36, height: 32)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(L(shown ? "hide" : "show"))
                    }
                    if let actions { actions }
                }
            }
            .padding(.horizontal, 14).padding(.vertical, 10)
            .fieldGlass(focused: focused, error: error != nil)
            .contentShape(Rectangle())
            .onTapGesture { if usesSecretField { secretFocused = true } else { plainFocused = true } }
            if let error {
                Note(text: error, color: Palette.danger)
            } else if let supporting {
                Note(text: supporting, color: Palette.mute)
            }
        }
        .onAppear { text = show(value) }
        .onChangeCompat(of: value) { _, new in
            let shownText = show(new)
            if shownText != text { text = shownText }
        }
        .onChangeCompat(of: text) { _, typed in
            guard let next = accept(typed, value) else {
                text = show(value)
                return
            }
            let shownText = show(next)
            if shownText != typed { text = shownText }
            if next != value { onChange(next) }
        }
    }

    private var prompt: Text? {
        guard let hint, !hint.isEmpty, hint != label else { return nil }
        return Text(hint).foregroundColor(Palette.mute)
    }

    @ViewBuilder private var input: some View {
        if usesSecretField {
            SecretTextField(
                text: $text,
                secure: !shown,
                placeholder: hint.flatMap { !$0.isEmpty && $0 != label ? $0 : nil },
                font: .scaled(mono ? "GeistMono-Medium" : "Geist-Regular", size: mono ? 15 : 16),
                textColor: UIColor(Palette.text),
                placeholderColor: UIColor(Palette.mute),
                tint: UIColor(look.accent),
                keyboard: keyboard,
                returnKey: onSubmit == nil ? .next : .done,
                focused: $secretFocused,
                onSubmit: onSubmit
            )
            .frame(minHeight: 22)
        } else {
            plainInput
        }
    }

    @ViewBuilder private var plainInput: some View {
        Group {
            if multiline {
                GrowingTextField(text: $text, prompt: prompt, lines: 3...14)
            } else {
                TextField("", text: $text, prompt: prompt)
            }
        }
        .font(mono ? .geistMono(15) : .kcBody)
        .foregroundStyle(Palette.text)
        .keyboardType(keyboard)
        .textInputAutocapitalization(capitalization)
        .autocorrectionDisabled()
        .focused($plainFocused)
        .submitLabel(onSubmit == nil ? (multiline ? .return : .next) : .done)
        .onSubmit { onSubmit?() }
    }
}

// MARK: - Custom fields

/// The placeholder for a custom field's value, by its kind.
private func valueHint(_ kind: String) -> String {
    switch kind {
    case "hidden": return L("itm_value_hidden")
    case "multiline": return L("itm_value_multiline")
    case "multiline_hidden": return L("itm_value_multiline_hidden")
    case "url": return "https://…"
    case "email": return L("itm_value_email")
    case "phone": return L("itm_value_phone")
    default: return L("itm_value")
    }
}

/// The person's own fields: name and value each, reordered with the arrows.
struct CustomFieldsEditor: View {
    @Binding var fields: [CustomFieldInput]
    let kinds: [FieldKindInfo]
    let onAdd: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if !fields.isEmpty { SectionLabel(L("itm_custom_fields")).padding(.top, 4) }
            ForEach(Array(fields.indices), id: \.self) { index in
                if fields.indices.contains(index) {
                    fieldCard(index)
                }
            }
            ItemSmallAction(text: L("itm_add_field"), symbol: "plus", action: onAdd)
        }
    }

    private func fieldCard(_ index: Int) -> some View {
        let field = fields[index]
        let info = kinds.first { $0.key == field.kind }
        let problem: String? = field.value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? nil : KeycoveCore.checkFieldValue(kind: field.kind, value: field.value)
        return Panel {
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 0) {
                    Image(systemName: fieldKindSymbol(field.kind)).font(.system(size: 14)).foregroundStyle(Palette.mute)
                    Text(info?.label ?? field.kind).font(.kcLabel).foregroundStyle(Palette.mute).padding(.leading, 8)
                    Spacer()
                    ItemIconButton(symbol: "arrow.up", color: index > 0 ? Palette.dim : Palette.line, label: L("itm_move_up")) {
                        if index > 0 { fields.swapAt(index, index - 1) }
                    }
                    ItemIconButton(symbol: "arrow.down", color: index < fields.count - 1 ? Palette.dim : Palette.line, label: L("itm_move_down")) {
                        if index < fields.count - 1 { fields.swapAt(index, index + 1) }
                    }
                    ItemIconButton(symbol: "trash", label: L("itm_remove")) {
                        if fields.indices.contains(index) { fields.remove(at: index) }
                    }
                }
                VStack(spacing: 8) {
                    EditField(
                        label: L("itm_field_name"), value: field.name, capitalization: .sentences,
                        onChange: { if fields.indices.contains(index) { fields[index].name = $0 } }
                    )
                    EditField(
                        label: valueHint(field.kind), value: field.value,
                        secret: info?.hidden ?? false, mono: info?.hidden ?? false, multiline: info?.multiline ?? false,
                        keyboard: customKeyboard(field.kind), error: problem,
                        onChange: { if fields.indices.contains(index) { fields[index].value = $0 } }
                    )
                }
            }
            .padding(.leading, 12).padding(.trailing, 6).padding(.top, 4).padding(.bottom, 12)
        }
    }

    private func customKeyboard(_ kind: String) -> UIKeyboardType {
        switch kind {
        case "url": return .URL
        case "email": return .emailAddress
        case "phone": return .phonePad
        default: return .default
        }
    }
}

/// The "add a field" sheet's list of kinds.
struct FieldKindPicker: View {
    let kinds: [FieldKindInfo]
    let onPick: (FieldKindInfo) -> Void
    @Environment(\.look) private var look

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                Text(L("itm_field_type_q")).font(.kcHeadline).foregroundStyle(Palette.text)
                    .padding(.horizontal, 12).padding(.vertical, 14)
                ForEach(kinds, id: \.key) { kind in
                    Button { onPick(kind) } label: {
                        HStack(spacing: 16) {
                            Image(systemName: fieldKindSymbol(kind.key)).foregroundStyle(look.accentText).frame(width: 24)
                            Text(kind.label).font(.kcBody).foregroundStyle(Palette.text)
                            Spacer()
                        }
                        .padding(.horizontal, 12)
                        .frame(minHeight: 56)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 12).padding(.bottom, 16)
        }
        .background(Palette.surface)
        .sheetLook([.medium, .large], indicator: true)
    }
}

// MARK: - Tags

/// Tags as chips, with a field to add more and the vault's other tags as suggestions.
struct TagsEditor: View {
    @Binding var tags: [String]
    let known: [String]
    @State private var typed = ""
    @Environment(\.look) private var look

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionLabel(L("itm_tags")).padding(.top, 4)
            if !tags.isEmpty {
                ItemFlow {
                    ForEach(tags, id: \.self) { tag in
                        Button { tags.removeAll { $0 == tag } } label: {
                            HStack(spacing: 6) {
                                Text("#\(tag)").font(.kcButton).foregroundStyle(Palette.text)
                                Image(systemName: "xmark").font(.system(size: 11, weight: .semibold)).foregroundStyle(Palette.dim)
                            }
                            .padding(.leading, 12).padding(.trailing, 10)
                            .frame(minHeight: 36)
                            .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(look.accent.opacity(0.16)))
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(L("itm_remove"))
                    }
                }
            }
            EditField(
                label: L("itm_add_tag"), value: typed,
                actions: typed.trimmingCharacters(in: .whitespaces).isEmpty ? nil : AnyView(
                    ItemIconButton(symbol: "plus", color: look.accentText, label: L("itm_add")) { add(typed) }
                ),
                onSubmit: { add(typed) },
                onChange: { text in
                    if text.hasSuffix(",") { add(String(text.dropLast())) } else { typed = text }
                }
            )
            let suggestions = known.filter { tag in
                !tags.contains { $0.caseInsensitiveCompare(tag) == .orderedSame }
                    && (typed.trimmingCharacters(in: .whitespaces).isEmpty || tag.localizedCaseInsensitiveContains(typed.trimmingCharacters(in: .whitespaces)))
            }.prefix(10)
            if !suggestions.isEmpty {
                ItemFlow {
                    ForEach(Array(suggestions), id: \.self) { tag in
                        ChoiceChip(text: "#\(tag)", selected: false) { add(tag) }
                    }
                }
            }
        }
    }

    private func add(_ tag: String) {
        var clean = tag.trimmingCharacters(in: .whitespaces)
        if clean.hasPrefix("#") { clean.removeFirst() }
        clean = clean.trimmingCharacters(in: .whitespaces)
        if !clean.isEmpty, !tags.contains(where: { $0.caseInsensitiveCompare(clean) == .orderedSame }) {
            tags.append(clean)
        }
        typed = ""
    }
}

// MARK: - App links

/// A login's app links: listed, removed with the cross; added in a sheet.
struct AppsEditor: View {
    @Binding var apps: [AppLinkInput]
    let platforms: [PlatformInfo]
    let onAdd: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            SectionLabel(L("itm_apps")).padding(.top, 4)
            ItemHint(text: L("itm_apps_text"))
            if !apps.isEmpty {
                Panel {
                    ForEach(Array(apps.enumerated()), id: \.offset) { index, link in
                        if index > 0 { RowDivider() }
                        let platform = platforms.first { $0.key == link.platform }
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(appName(link)).font(.kcBody).foregroundStyle(Palette.text)
                                let parts = [
                                    platform?.label ?? link.platform,
                                    (!link.id.trimmingCharacters(in: .whitespaces).isEmpty && !link.name.trimmingCharacters(in: .whitespaces).isEmpty) ? link.id : nil,
                                    link.title.trimmingCharacters(in: .whitespaces).isEmpty ? nil : L("itm_title_contains", link.title),
                                ].compactMap { $0 }
                                Text(parts.joined(separator: " · ")).font(.kcLabel).foregroundStyle(Palette.mute)
                            }
                            .padding(.vertical, 8)
                            Spacer()
                            ItemIconButton(symbol: "xmark", label: L("itm_remove")) {
                                if apps.indices.contains(index) { apps.remove(at: index) }
                            }
                        }
                        .padding(.leading, 16).padding(.trailing, 4)
                        .frame(minHeight: 56)
                    }
                }
            }
            ItemSmallAction(text: L("itm_add_app"), symbol: "plus", action: onAdd)
        }
    }

    private func appName(_ link: AppLinkInput) -> String {
        if !link.name.trimmingCharacters(in: .whitespaces).isEmpty { return link.name }
        if !link.id.trimmingCharacters(in: .whitespaces).isEmpty { return link.id }
        return link.title
    }
}

/// The sheet that adds an app link: platform, its app ID, a window title (desktop), a name.
struct AddAppSheet: View {
    let platforms: [PlatformInfo]
    let onAdd: (AppLinkInput) -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var platform: PlatformInfo?
    @State private var id = ""
    @State private var title = ""
    @State private var name = ""
    @State private var error: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                Text(L("itm_add_app")).font(.kcHeadline).foregroundStyle(Palette.text)
                SectionLabel(L("itm_platform"))
                ItemFlow {
                    ForEach(platforms, id: \.key) { option in
                        ChoiceChip(text: option.label, selected: platform?.key == option.key) {
                            platform = option
                            error = nil
                        }
                    }
                }
                EditField(
                    label: platform?.idLabel ?? "ID", value: id, hint: platform?.idExample, mono: true, error: error,
                    accept: { typed, _ in typed.trimmingCharacters(in: .whitespaces) },
                    onChange: { id = $0; error = nil }
                )
                if platform?.hasWindows == true {
                    EditField(label: L("itm_app_title"), value: title, hint: L("itm_app_title_hint"), onChange: { title = $0; error = nil })
                    ItemHint(text: L("itm_app_title_text"))
                }
                EditField(label: L("itm_app_name"), value: name, hint: L("itm_app_name_hint"), capitalization: .words, onChange: { name = $0 })
                PrimaryButton(title: L("itm_add")) { add() }
            }
            .padding(20)
        }
        .background(Palette.surface)
        .sheetLook([.large], indicator: true)
        .onAppear {
            if platform == nil { platform = platforms.first { $0.key == "ios" } ?? platforms.first }
        }
    }

    private func add() {
        guard let current = platform else { return }
        let windows = current.hasWindows
        let idEmpty = id.trimmingCharacters(in: .whitespaces).isEmpty
        let titleEmpty = title.trimmingCharacters(in: .whitespaces).isEmpty
        if idEmpty && (!windows || titleEmpty) {
            error = L(windows ? "itm_app_id_or_title" : "itm_app_id_needed")
            return
        }
        onAdd(AppLinkInput(
            platform: current.key,
            id: id.trimmingCharacters(in: .whitespaces),
            title: windows ? title.trimmingCharacters(in: .whitespaces) : "",
            name: name.trimmingCharacters(in: .whitespaces)
        ))
        dismiss()
    }
}

// MARK: - Kind picker

/// Every addable kind, to change what a new item is.
struct KindPickerSheet: View {
    let current: String
    let onPick: (String) -> Void

    @Environment(\.dismiss) private var dismiss
    @Environment(\.look) private var look
    private let kinds = KeycoveCore.kinds().filter { $0.addable }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                Text(L("ios_pick_kind")).font(.kcHeadline).foregroundStyle(Palette.text)
                    .padding(.horizontal, 12).padding(.vertical, 14)
                ForEach(kinds, id: \.kind) { info in
                    Button {
                        onPick(info.kind)
                        dismiss()
                    } label: {
                        HStack(spacing: 14) {
                            GlyphTile(glyph: info.glyph, size: 36)
                            Text(info.name).font(.kcBody).foregroundStyle(Palette.text)
                            Spacer()
                            if info.kind == current {
                                Image(systemName: "checkmark").foregroundStyle(look.accentText)
                            }
                        }
                        .padding(.horizontal, 12)
                        .frame(minHeight: 56)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 12).padding(.bottom, 16)
        }
        .background(Palette.surface)
        .sheetLook([.medium, .large], indicator: true)
    }
}
