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

/// The options last used, for this process: the generator opens as it was left.
private enum GeneratorMemory {
    static var last: PasswordOptions?
}

/// The password generator as a sheet: length, character sets, symbols and a strength rating of the settings, as on the
/// desktop. `onUse` gets the password the person picked; the sheet closes itself.
struct PasswordGeneratorSheet: View {
    let onUse: (String) -> Void

    @Environment(\.dismiss) private var dismiss
    @Environment(\.look) private var look
    @State private var options = GeneratorMemory.last ?? KeycoveCore.passwordOptions()
    @State private var password = ""
    private let presets = KeycoveCore.symbolPresets()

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
                    }
                }
                .padding(.leading, 14)
                .background(RoundedRectangle(cornerRadius: fieldRadius, style: .continuous).fill(Palette.field))
                .onTapGesture { regenerate() }
                VStack(alignment: .leading, spacing: 6) {
                    ItemMeter(fraction: Double(rating.fraction), color: itemRatingColor(rating.level))
                    Text(L("itm_bits", rating.label, Int32(rating.bits)))
                        .font(.kcLabel).foregroundStyle(itemRatingColor(rating.level))
                }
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
                    in: 8...64, step: 1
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
                        onUse(password)
                        dismiss()
                    }
                }
                .padding(.top, 4)
            }
            .padding(20)
        }
        .background(Palette.surface)
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
        .onAppear { regenerate() }
    }

    private func regenerate() {
        password = (try? KeycoveCore.generatePasswordWith(options: options)) ?? ""
    }

    private func change(_ next: PasswordOptions) {
        // At least one kind of character stays on.
        if !next.lowercase && !next.uppercase && !next.digits && !next.symbols { return }
        options = next
        GeneratorMemory.last = next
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
