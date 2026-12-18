import SwiftUI
import KeycoveCore

private let minLength = 8
private let maxLength = 64

/// The generator's choices, remembered between visits (they hold no secret).
private enum GeneratorPrefs {
    static func load() -> PasswordOptions {
        let defaults = KeycoveCore.passwordOptions()
        let store = Shared.defaults
        guard store.object(forKey: "gen_length") != nil else { return defaults }
        var options = defaults
        let length = store.integer(forKey: "gen_length")
        options.length = UInt32(min(max(length, minLength), maxLength))
        options.lowercase = store.object(forKey: "gen_lower") as? Bool ?? defaults.lowercase
        options.uppercase = store.object(forKey: "gen_upper") as? Bool ?? defaults.uppercase
        options.digits = store.object(forKey: "gen_digits") as? Bool ?? defaults.digits
        options.symbols = store.object(forKey: "gen_symbols") as? Bool ?? defaults.symbols
        if let chars = store.string(forKey: "gen_symbol_chars"), !chars.isEmpty { options.symbolChars = chars }
        options.avoidAmbiguous = store.object(forKey: "gen_ambiguous") as? Bool ?? defaults.avoidAmbiguous
        return options
    }

    static func save(_ options: PasswordOptions) {
        let store = Shared.defaults
        store.set(Int(options.length), forKey: "gen_length")
        store.set(options.lowercase, forKey: "gen_lower")
        store.set(options.uppercase, forKey: "gen_upper")
        store.set(options.digits, forKey: "gen_digits")
        store.set(options.symbols, forKey: "gen_symbols")
        store.set(options.symbolChars, forKey: "gen_symbol_chars")
        store.set(options.avoidAmbiguous, forKey: "gen_ambiguous")
    }
}

private func generate(_ options: PasswordOptions) -> String {
    (try? KeycoveCore.generatePasswordWith(options: options)) ?? ""
}

/// The password generator on its own, like the desktop's.
@MainActor
struct GeneratorScreen: View {
    @State private var options: PasswordOptions
    @State private var password: String
    @State private var copied = false
    /// When the current password started settling out of random glyphs.
    @State private var scrambleStart: Date?
    private let symbols: String
    private let presets: [SymbolPreset]

    init() {
        let loaded = GeneratorPrefs.load()
        _options = State(initialValue: loaded)
        _password = State(initialValue: generate(loaded))
        symbols = KeycoveCore.allSymbols()
        presets = KeycoveCore.symbolPresets()
    }

    private var rating: Rating { KeycoveCore.optionsRating(options: options) }

    private func regenerate() {
        password = generate(options)
        copied = false
        scrambleStart = Date()
    }

    private func change(_ edit: (inout PasswordOptions) -> Void) {
        var next = options
        edit(&next)
        next.length = UInt32(min(max(Int(next.length), minLength), maxLength))
        // At least one kind of character, and at least one symbol when symbols are on.
        if !(next.lowercase || next.uppercase || next.digits || next.symbols) { return }
        if next.symbols && next.symbolChars.isEmpty { return }
        if next == options { return }
        options = next
        GeneratorPrefs.save(next)
        regenerate()
    }

    private func inOrder(_ chosen: Set<Character>) -> String {
        String(symbols.filter { chosen.contains($0) })
    }

    var body: some View {
        let rating = self.rating
        let color = toolsScoreColor(Int(rating.score))
        ToolsForm(L("tools_gen_title")) {
            // The password, decoding out of random glyphs after each change.
            Panel {
                VStack(spacing: 14) {
                    ScrambledPassword(password: password, start: scrambleStart, options: options)
                    HStack(spacing: 10) {
                        ToolsMeter(fraction: Double(rating.fraction), color: color)
                        Text(rating.label).font(.kcLabel).foregroundStyle(color)
                        Text(Lp("tools_gen_bits", Int(rating.bits.rounded())))
                            .font(.geistMono(12, relativeTo: .caption))
                            .foregroundStyle(Palette.mute)
                    }
                    HStack(spacing: 10) {
                        ToolsSecondaryButton(title: L("tools_gen_regenerate"), symbol: "arrow.clockwise", action: regenerate)
                        PrimaryButton(title: copied ? L("copied") : L("tools_gen_copy")) {
                            guard !password.isEmpty else { return }
                            Clipboard.copy(password, secret: true, toast: false)
                            copied = true
                        }
                    }
                }
                .padding(16)
            }

            SectionLabel(L("tools_gen_length"))
            Panel {
                VStack(spacing: 6) {
                    HStack(spacing: 4) {
                        Button { change { $0.length = UInt32(max(Int($0.length) - 1, minLength)) } } label: {
                            Image(systemName: "minus").font(.system(size: 17)).frame(width: 40, height: 40)
                        }
                        .disabled(Int(options.length) <= minLength)
                        .accessibilityLabel(L("tools_gen_shorter"))
                        Text(String(options.length))
                            .font(.geistMono(20))
                            .frame(width: 40)
                        Button { change { $0.length = UInt32(min(Int($0.length) + 1, maxLength)) } } label: {
                            Image(systemName: "plus").font(.system(size: 17)).frame(width: 40, height: 40)
                        }
                        .disabled(Int(options.length) >= maxLength)
                        .accessibilityLabel(L("tools_gen_longer"))
                        Spacer(minLength: 8)
                        HStack(spacing: 6) {
                            ForEach([16, 20, 32], id: \.self) { preset in
                                ToolsChoice(text: String(preset), selected: Int(options.length) == preset, mono: true) {
                                    change { $0.length = UInt32(preset) }
                                }
                            }
                        }
                    }
                    .foregroundStyle(Palette.dim)
                    Slider(
                        value: Binding(
                            get: { Double(options.length) },
                            set: { value in
                                let length = Int(value.rounded())
                                if length != Int(options.length) { change { $0.length = UInt32(length) } }
                            }
                        ),
                        in: Double(minLength)...Double(maxLength),
                        step: 1
                    )
                    .tint(Color.accentColor)
                }
                .padding(.horizontal, 16).padding(.vertical, 12)
            }

            SectionLabel(L("tools_gen_characters"))
            Panel {
                ToolsSwitchRow(title: L("tools_gen_lower"), isOn: options.lowercase) { on in change { $0.lowercase = on } }
                ToolsRule()
                ToolsSwitchRow(title: L("tools_gen_upper"), isOn: options.uppercase) { on in change { $0.uppercase = on } }
                ToolsRule()
                ToolsSwitchRow(title: L("tools_gen_digits"), isOn: options.digits) { on in change { $0.digits = on } }
                ToolsRule()
                ToolsSwitchRow(title: L("tools_gen_symbols"), isOn: options.symbols) { on in change { $0.symbols = on } }
                ToolsRule()
                ToolsSwitchRow(title: L("tools_gen_ambiguous"), isOn: options.avoidAmbiguous, hint: L("tools_gen_ambiguous_hint")) { on in
                    change { $0.avoidAmbiguous = on }
                }
            }

            if options.symbols {
                SectionLabel(L("tools_gen_special"))
                Panel {
                    let chosen = Set(options.symbolChars)
                    VStack(alignment: .leading, spacing: 12) {
                        ToolsFlow(spacing: 6) {
                            ForEach(presets, id: \.name) { preset in
                                ToolsChoice(text: preset.name, selected: Set(preset.chars) == chosen) {
                                    change { $0.symbolChars = inOrder(Set(preset.chars)) }
                                }
                            }
                        }
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 40), spacing: 6)], alignment: .leading, spacing: 6) {
                            ForEach(Array(symbols), id: \.self) { symbol in
                                let on = chosen.contains(symbol)
                                SymbolKey(symbol: symbol, on: on) {
                                    var next = chosen
                                    if on { next.remove(symbol) } else { next.insert(symbol) }
                                    if !next.isEmpty { change { $0.symbolChars = inOrder(next) } }
                                }
                            }
                        }
                        Text(Lp("tools_gen_symbol_count", chosen.count) + " · " + L("tools_gen_symbols_hint"))
                            .font(.kcCaption).foregroundStyle(Palette.mute)
                    }
                    .padding(16)
                }
            }

            SectionLabel(L("tools_gen_check_title"))
            PasswordChecker()
        }
        .homeTabBar(.generator)
    }
}

private struct SymbolKey: View {
    let symbol: Character
    let on: Bool
    let action: () -> Void

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 8, style: .continuous)
        Button(action: action) {
            Text(String(symbol))
                .font(.geistMono(17))
                .foregroundStyle(on ? Palette.text : Palette.mute.opacity(0.5))
                .frame(width: 40, height: 40)
                .background(shape.fill(on ? Palette.raised : Palette.background.opacity(0.4)))
                .overlay(shape.stroke(on ? Palette.line : Palette.line.opacity(0.4), lineWidth: 1))
        }
        .buttonStyle(.plain)
    }
}

/// How long a password of `length` characters takes to settle, as on the desktop (seconds).
private func scrambleSeconds(_ length: Int) -> Double {
    min(0.16 + 0.01 * Double(length), 0.56)
}

/// The password in big type: digits in the accent, symbols in amber, settling left to right.
private struct ScrambledPassword: View {
    let password: String
    let start: Date?
    let options: PasswordOptions
    /// The animation that finished (so it stops redrawing).
    @State private var finished: Date?
    @Environment(\.look) private var look

    var body: some View {
        let total = scrambleSeconds(password.count)
        let animating = start != nil && finished != start && Date().timeIntervalSince(start ?? Date()) < total
        Group {
            if animating, let start {
                TimelineView(.periodic(from: start, by: 0.03)) { context in
                    render(elapsed: context.date.timeIntervalSince(start), total: total)
                }
            } else {
                render(elapsed: total, total: total)
            }
        }
        .frame(maxWidth: .infinity, minHeight: 64, alignment: .leading)
        .padding(14)
        .background(RoundedRectangle(cornerRadius: fieldRadius, style: .continuous).fill(Palette.background.opacity(0.6)))
        .overlay(RoundedRectangle(cornerRadius: fieldRadius, style: .continuous).stroke(Palette.line, lineWidth: 1))
        .task(id: start) {
            guard let start else { return }
            try? await Task.sleep(nanoseconds: UInt64((scrambleSeconds(password.count) + 0.05) * 1_000_000_000))
            if !Task.isCancelled { finished = start }
        }
    }

    private func render(elapsed: Double, total: Double) -> some View {
        let settled: Int
        if elapsed >= total {
            settled = password.count
        } else {
            let progress = elapsed / total
            settled = Int((1 - (1 - progress) * (1 - progress)) * Double(password.count))
        }
        let pool = Array(glyphPool(options))
        let frame = UInt64(max(elapsed, 0) / 0.045)
        var text = AttributedString()
        for (index, character) in password.enumerated() {
            var piece: AttributedString
            if index >= settled {
                piece = AttributedString(String(glyph(pool, index: index, frame: frame)))
                piece.foregroundColor = Palette.mute
            } else {
                piece = AttributedString(String(character))
                if character.isNumber {
                    piece.foregroundColor = look.accentText
                } else if character.isLetter {
                    piece.foregroundColor = Palette.text
                } else {
                    piece.foregroundColor = Palette.warn
                }
            }
            text.append(piece)
        }
        return Text(text)
            .font(.geistMono(21))
            .tracking(0.5)
            .lineSpacing(4)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private func glyphPool(_ options: PasswordOptions) -> String {
    var pool = ""
    if options.lowercase { pool += "abcdefghijkmnopqrstuvwxyz" }
    if options.uppercase { pool += "ABCDEFGHJKLMNPQRSTUVWXYZ" }
    if options.digits { pool += "23456789" }
    if options.symbols { pool += options.symbolChars }
    return pool.isEmpty ? "#" : pool
}

/// A throwaway glyph for position `index` at `frame`: decoration only, never the password.
private func glyph(_ pool: [Character], index: Int, frame: UInt64) -> Character {
    var x = (frame << 20) ^ (UInt64(index) &* 0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03
    x ^= x >> 30
    x = x &* 0xBF58_476D_1CE4_E5B9
    x ^= x >> 27
    x = x &* 0x94D0_49BB_1331_11EB
    x ^= x >> 31
    return pool[Int(x % UInt64(pool.count))]
}

/// Rates a password typed in, the way the vault rates saved ones.
private struct PasswordChecker: View {
    @State private var typed = ""
    @State private var rating: Rating?

    var body: some View {
        Panel {
            VStack(alignment: .leading, spacing: 10) {
                Text(L("tools_gen_check_text")).font(.kcCaption).foregroundStyle(Palette.dim)
                KcField(label: L("tools_gen_check_field"), text: $typed, secret: true, submitLabel: .done)
                if let rating {
                    HStack(spacing: 10) {
                        ToolsMeter(fraction: Double(rating.fraction), color: toolsScoreColor(Int(rating.score)))
                        if rating.score >= 3 {
                            Image(systemName: "checkmark").font(.system(size: 12, weight: .bold)).foregroundStyle(Palette.success)
                        }
                        Text(rating.label).font(.kcLabel).foregroundStyle(toolsScoreColor(Int(rating.score)))
                    }
                }
            }
            .padding(16)
        }
        .task(id: typed) {
            let text = typed
            if text.isEmpty {
                rating = nil
                return
            }
            try? await Task.sleep(nanoseconds: 120_000_000)
            if Task.isCancelled { return }
            let result = await Task.detached(priority: .userInitiated) { KeycoveCore.passwordRating(password: text) }.value
            if !Task.isCancelled { rating = result }
        }
    }
}
