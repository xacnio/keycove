import SwiftUI
import KeycoveCore

/// The colour of a `Rating.level`.
func itemRatingColor(_ level: String) -> Color {
    switch level {
    case "very_weak", "weak": return Palette.danger
    case "fair": return Palette.warn
    default: return Palette.success
    }
}

/// A thin meter filled to `fraction`.
struct ItemMeter: View {
    let fraction: Double
    let color: Color

    var body: some View {
        GeometryReader { proxy in
            ZStack(alignment: .leading) {
                Capsule().fill(Palette.line)
                Capsule().fill(color).frame(width: proxy.size.width * min(max(fraction, 0.02), 1))
            }
        }
        .frame(height: 5)
    }
}

/// The password generator as a sheet: length, character sets, symbols and a strength rating of the settings, as on the
/// desktop. `onUse` gets the password the person picked; the sheet closes itself.
struct PasswordGeneratorSheet: View {
    let onUse: (String) -> Void

    @Environment(\.dismiss) private var dismiss
    @Environment(\.look) private var look
    /// This profile's generator choices (the tools' generator keeps the same): the sheet opens as it was left.
    @State private var options = GeneratorPrefs.load()
    @State private var password = ""
    /// The saved templates (to apply in one tap) and the history the password used goes into.
    @ObservedObject private var kept = GeneratorKept.shared
    private let presets = KeycoveCore.symbolPresets()
    /// The length's bounds, the same on every app.
    private let limits = KeycoveCore.generatorLimits()

    private var rating: Rating { KeycoveCore.optionsRating(options: options) }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Text(L("itm_generator_title")).font(.kcTitle).foregroundStyle(Palette.text)
                    Spacer()
                    Button(L("ios_close")) { dismiss() }.font(.kcButton).foregroundStyle(look.accentText)
                }
                HStack(spacing: 0) {
                    Text(password)
                        .font(.geistMono(17))
                        .foregroundStyle(Palette.text)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.vertical, 14)
                    ItemIconButton(symbol: "arrow.clockwise", label: L("regenerate")) { regenerate() }
                    ItemIconButton(symbol: "doc.on.doc", color: look.accentText, label: L("copy")) {
                        Clipboard.copy(password, secret: true)
                        kept.remember(password)
                    }
                }
                .padding(.leading, 14)
                .background(RoundedRectangle(cornerRadius: fieldRadius, style: .continuous).fill(Palette.field))
                .onTapGesture { regenerate() }
                VStack(alignment: .leading, spacing: 6) {
                    ItemMeter(fraction: Double(rating.fraction), color: itemRatingColor(rating.level))
                    Text(strengthText(rating))
                        .font(.kcLabel).foregroundStyle(itemRatingColor(rating.level))
                }
                if !kept.templates.isEmpty { templateChips }
                HStack {
                    Text(L("length")).font(.kcBody).foregroundStyle(Palette.text)
                    Spacer()
                    Text("\(options.length)").font(.kcBodyMedium).foregroundStyle(Palette.text)
                }
                Slider(
                    value: Binding(
                        get: { Double(options.length) },
                        set: { value in
                            var next = options
                            next.length = UInt32(value)
                            change(next)
                        }
                    ),
                    in: Double(limits.min)...Double(limits.max), step: 1
                )
                .tint(look.accent)
                ItemSwitchRow(label: L("itm_lowercase"), isOn: flag(\.lowercase))
                ItemSwitchRow(label: L("itm_uppercase"), isOn: flag(\.uppercase))
                ItemSwitchRow(label: L("numbers"), isOn: flag(\.digits))
                ItemSwitchRow(label: L("symbols"), isOn: flag(\.symbols))
                if options.symbols && !presets.isEmpty {
                    Text(L("itm_symbol_set")).font(.kcLabel).foregroundStyle(Palette.mute)
                    ItemFlow {
                        ForEach(presets, id: \.name) { preset in
                            ChoiceChip(text: preset.name, selected: options.symbolChars == preset.chars) {
                                var next = options
                                next.symbolChars = preset.chars
                                change(next)
                            }
                        }
                    }
                    Text(options.symbolChars).font(.geistMono(13)).foregroundStyle(Palette.dim)
                }
                ItemSwitchRow(label: L("itm_avoid_ambiguous"), subtitle: L("itm_avoid_ambiguous_text"), isOn: flag(\.avoidAmbiguous))
                HStack(spacing: 8) {
                    QuietButton(L("regenerate"), color: Palette.dim) { regenerate() }
                    PrimaryButton(title: L("use_password_this"), enabled: !password.isEmpty) {
                        kept.remember(password)
                        onUse(password)
                        dismiss()
                    }
                }
                .padding(.top, 4)
            }
            .padding(20)
        }
        .background(Palette.surface)
        .sheetLook([.large], indicator: true)
        .onAppear {
            kept.load()
            regenerate()
        }
    }

    /// "Custom" and one chip per saved template: a tap applies its choices.
    private var templateChips: some View {
        let chosen = kept.matching(options)?.id
        return VStack(alignment: .leading, spacing: 6) {
            Text(L("tools_gen_templates")).font(.kcLabel).foregroundStyle(Palette.mute)
            ItemFlow {
                ChoiceChip(text: L("tools_gen_template_custom"), selected: chosen == nil) {}
                ForEach(kept.templates, id: \.id) { template in
                    ChoiceChip(text: template.name, selected: chosen == template.id) { change(template.options) }
                }
            }
        }
    }

    /// "Very strong · 84 bits · Cracked in: centuries" (the time a leaked fast hash gives it up).
    private func strengthText(_ rating: Rating) -> String {
        let strength = L("itm_bits", rating.label, Int32(rating.bits))
        return rating.crackTime.isEmpty ? strength : strength + " · " + L("tools_gen_crack_short", rating.crackTime)
    }

    private func regenerate() {
        password = (try? KeycoveCore.generatePasswordWith(options: options)) ?? ""
    }

    private func change(_ next: PasswordOptions) {
        // At least one kind of character stays on.
        if !next.lowercase && !next.uppercase && !next.digits && !next.symbols { return }
        options = GeneratorPrefs.save(next)
        regenerate()
    }

    private func flag(_ path: WritableKeyPath<PasswordOptions, Bool>) -> Binding<Bool> {
        Binding(
            get: { options[keyPath: path] },
            set: { value in
                var next = options
                next[keyPath: path] = value
                change(next)
            }
        )
    }
}
