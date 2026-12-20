import SwiftUI
import KeycoveCore

/// The length's bounds, the same on every app.
private let limits = KeycoveCore.generatorLimits()
private var minLength: Int { Int(limits.min) }
private var maxLength: Int { Int(limits.max) }

/// The generator's choices, remembered between visits for each profile by the core (they hold no secret): the tools'
/// generator, the editor's sheet and the Share sheet all start from them and keep what was changed.
enum GeneratorPrefs {
    /// Read back through the shared rule: the length within range, at least one kind of character, some symbols.
    static func load() -> PasswordOptions {
        // The choices from before the core kept them go to the profile in use, once.
        Shared.moveGeneratorOptions()
        return KeycoveCore.generatorOptions()
    }

    /// Keeps `options` (normalized by the core) and returns them as kept.
    @discardableResult
    static func save(_ options: PasswordOptions) -> PasswordOptions {
        (try? KeycoveCore.setGeneratorOptions(options: options)) ?? options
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
    /// The sheet over the lower half, if one is up. The password stays in sight above it and changes as the choices do.
    @State private var sheet: GeneratorSheetKind?
    /// The symbols field as typed (in the order typed); the choice itself is `options.symbolChars`.
    @State private var typedSymbols: String
    /// The vault's history of copied passwords and its saved templates.
    @ObservedObject private var kept = GeneratorKept.shared
    private let symbols: String
    private let presets: [SymbolPreset]

    init() {
        let loaded = GeneratorPrefs.load()
        _options = State(initialValue: loaded)
        _password = State(initialValue: generate(loaded))
        _typedSymbols = State(initialValue: loaded.symbolChars)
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
        if Set(typedSymbols) != Set(next.symbolChars) { typedSymbols = next.symbolChars }
        regenerate()
    }

    private func inOrder(_ chosen: Set<Character>) -> String {
        String(symbols.filter { chosen.contains($0) })
    }

    var body: some View {
        let rating = self.rating
        let color = toolsScoreColor(Int(rating.score))
        ToolsForm(L("tools_gen_title"), scrolls: false) {
            // The password, decoding out of random glyphs after each change, with its length under it. The whole page
            // fits on the screen: the choices that take room open in sheets.
            Panel {
                VStack(spacing: 12) {
                    ScrambledPassword(password: password, start: scrambleStart, options: options)
                    // "84 bits · centuries": the time a leaked fast hash gives it up, on the bits' line so the page
                    // still fits without scrolling.
                    HStack(spacing: 10) {
                        ToolsMeter(fraction: Double(rating.fraction), color: color).frame(minWidth: 32)
                        Text(rating.label).font(.kcLabel).foregroundStyle(color).lineLimit(1)
                        Text(bitsAndCrackTime(rating))
                            .font(.geistMono(12, relativeTo: .caption))
                            .foregroundStyle(Palette.mute)
                            .lineLimit(1)
                            .minimumScaleFactor(0.8)
                    }
                    lengthControls
                    HStack(spacing: 10) {
                        ToolsSecondaryButton(title: L("tools_gen_regenerate"), symbol: "arrow.clockwise", action: regenerate)
                        PrimaryButton(title: copied ? L("copied") : L("tools_gen_copy")) {
                            guard !password.isEmpty else { return }
                            Clipboard.copy(password, secret: true, toast: false)
                            copied = true
                            kept.remember(password)
                        }
                    }
                }
                .padding(16)
            }

            // Two by two, then the checker: the whole page fits without scrolling.
            Panel {
                tileLine(
                    GeneratorOpenRow(title: L("tools_gen_characters"), shown: charactersSummary) { sheet = .characters },
                    GeneratorOpenRow(title: L("tools_gen_templates"), shown: templatesSummary) { sheet = .templates }
                )
                ToolsRule()
                tileLine(
                    GeneratorOpenRow(title: L("tools_gen_special"), shown: options.symbols ? symbolsSummary : "—", enabled: options.symbols) {
                        sheet = .symbols
                    },
                    GeneratorOpenRow(title: L("tools_gen_history"), shown: historySummary) { sheet = .history }
                )
                ToolsRule()
                GeneratorOpenRow(title: L("tools_gen_check_title"), shown: L("tools_gen_check_text")) { sheet = .check }
            }
        }
        .homeTabBar(.generator)
        .onAppear { kept.load() }
        .sheet(item: $sheet) { kind in
            switch kind {
            case .characters:
                GeneratorSheet(title: L("tools_gen_characters")) { charactersPanel }
            case .symbols:
                GeneratorSheet(title: L("tools_gen_special")) { symbolsPanel }
            case .check:
                GeneratorSheet(title: L("tools_gen_check_title")) { PasswordChecker() }
            case .templates:
                GeneratorSheet(title: L("tools_gen_templates")) {
                    GeneratorTemplatesPanel(options: options) { template in
                        change { $0 = template.options }
                        sheet = nil
                    }
                }
            case .history:
                GeneratorSheet(title: L("tools_gen_history")) { GeneratorHistoryPanel() }
            }
        }
    }

    /// "Length 20" and the common lengths over the slider, with a step either way at its ends.
    private var lengthControls: some View {
        VStack(spacing: 2) {
            HStack(spacing: 8) {
                Text(L("tools_gen_length")).font(.kcLabel).foregroundStyle(Palette.dim)
                Text(String(options.length)).font(.geistMono(20)).foregroundStyle(Palette.text)
                Spacer(minLength: 8)
                HStack(spacing: 6) {
                    ForEach([16, 20, 32], id: \.self) { preset in
                        ToolsChoice(text: String(preset), selected: Int(options.length) == preset, mono: true) {
                            change { $0.length = UInt32(preset) }
                        }
                    }
                }
            }
            HStack(spacing: 4) {
                Button { change { $0.length = UInt32(max(Int($0.length) - 1, minLength)) } } label: {
                    Image(systemName: "minus").font(.system(size: 17)).frame(width: 36, height: 36)
                }
                .disabled(Int(options.length) <= minLength)
                .accessibilityLabel(L("tools_gen_shorter"))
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
                Button { change { $0.length = UInt32(min(Int($0.length) + 1, maxLength)) } } label: {
                    Image(systemName: "plus").font(.system(size: 17)).frame(width: 36, height: 36)
                }
                .disabled(Int(options.length) >= maxLength)
                .accessibilityLabel(L("tools_gen_longer"))
            }
            .foregroundStyle(Palette.dim)
        }
    }

    /// Two tiles side by side, as tall as the taller, with a thin rule between them.
    private func tileLine<Left: View, Right: View>(_ left: Left, _ right: Right) -> some View {
        HStack(spacing: 0) {
            left.frame(maxWidth: .infinity)
            Rectangle().fill(Palette.line).frame(width: 1).padding(.vertical, 10)
            right.frame(maxWidth: .infinity)
        }
        .fixedSize(horizontal: false, vertical: true)
    }

    /// "84 bits · centuries", or only the bits when the core gave no time.
    private func bitsAndCrackTime(_ rating: Rating) -> String {
        let bits = Lp("tools_gen_bits", Int(rating.bits.rounded()))
        return rating.crackTime.isEmpty ? bits : bits + " · " + rating.crackTime
    }

    /// The kinds of character on, in short: "a–z · A–Z · 0–9 · !@#".
    private var charactersSummary: String { generatorCharactersSummary(options) }

    /// The template the choices are, else "Custom".
    private var templatesSummary: String { kept.matching(options)?.name ?? L("tools_gen_template_custom") }

    /// "3 passwords", or "Off" while the history keeps nothing.
    private var historySummary: String {
        kept.hours == 0 ? generatorKeepLabel(0) : Lp("tools_gen_history_count", kept.history.count)
    }

    /// The symbol set's name when it is one of the presets, and how many symbols are on.
    private var symbolsSummary: String {
        let chosen = Set(options.symbolChars)
        let preset = presets.first { Set($0.chars) == chosen }?.name
        return [preset, Lp("tools_gen_symbol_count", chosen.count)].compactMap { $0 }.joined(separator: " · ")
    }

    private var charactersPanel: some View {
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
    }

    private var symbolsPanel: some View {
        let chosen = Set(options.symbolChars)
        // The chosen symbols side by side, to edit by typing: anything else typed is dropped.
        let typed = Binding<String>(
            get: { typedSymbols },
            set: { text in
                let kept = String(text.filter { symbols.contains($0) })
                typedSymbols = kept
                let next = Set(kept)
                if !next.isEmpty && next != chosen { change { $0.symbolChars = inOrder(next) } }
            }
        )
        return VStack(alignment: .leading, spacing: 12) {
            KcField(label: L("tools_gen_characters"), text: typed, mono: true, keyboard: .asciiCapable, submitLabel: .done)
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
    }
}

/// The generator's sheets.
private enum GeneratorSheetKind: String, Identifiable {
    case characters, symbols, check, templates, history
    var id: String { rawValue }
}

/// A row that opens one of the generator's sheets: its title, what is chosen under it, a chevron.
private struct GeneratorOpenRow: View {
    let title: String
    let shown: String
    var enabled = true
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.kcBody).foregroundStyle(enabled ? Palette.text : Palette.mute).lineLimit(1)
                    Text(shown).font(.kcCaption).foregroundStyle(Palette.mute).lineLimit(1)
                }
                Spacer(minLength: 0)
                Image(systemName: "chevron.right").font(.system(size: 13, weight: .semibold)).foregroundStyle(Palette.mute)
            }
            .padding(.leading, 16).padding(.trailing, 10).padding(.vertical, 10)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
    }
}

private struct SheetContentHeight: PreferenceKey {
    static let defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) { value = max(value, nextValue()) }
}

/// A sheet only as tall as its content (iOS 16; before, a sheet is always full height), so the password above it stays
/// readable while the choices in it change.
private struct GeneratorSheet<Content: View>: View {
    let title: String
    @ViewBuilder let content: Content
    @State private var height: CGFloat = 360

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                Text(title).font(.kcHeadline).foregroundStyle(Palette.text)
                content
            }
            .padding(.horizontal, 20).padding(.top, 24).padding(.bottom, 16)
            .background(GeometryReader { proxy in
                Color.clear.preference(key: SheetContentHeight.self, value: proxy.size.height)
            })
        }
        .onPreferenceChange(SheetContentHeight.self) { measured in
            if measured > 0 { height = measured }
        }
        .sheetLook([.height(height)], indicator: true, background: Palette.background)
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
        // A fixed height: the type shrinks to fit a longer password instead of the box growing.
        .frame(maxWidth: .infinity, minHeight: 64, maxHeight: 64, alignment: .leading)
        .padding(.horizontal, 14).padding(.vertical, 10)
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
            .lineLimit(5)
            .minimumScaleFactor(0.45)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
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

/// Where the breach check of the typed password stands. It runs only when asked ("Check breaches"), never as one types.
private enum BreachCheck: Equatable {
    case idle
    case checking
    case found(UInt64)
    case clear
    case failed(String)
}

/// Rates a password typed in, the way the vault rates saved ones: how strong, how long it takes to crack, what gives it
/// away, whether the vault already uses it and (on request) whether it is in known breaches.
@MainActor
private struct PasswordChecker: View {
    @State private var typed = ""
    @State private var analysis: PasswordAnalysis?
    /// How many of the vault's logins use the typed password (nil until counted).
    @State private var uses: UInt32?
    @State private var breach: BreachCheck = .idle
    @State private var breachTask: Task<Void, Never>?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Panel {
                VStack(alignment: .leading, spacing: 10) {
                    Text(L("tools_gen_check_text")).font(.kcCaption).foregroundStyle(Palette.dim)
                    KcField(label: L("tools_gen_check_field"), text: $typed, secret: true, submitLabel: .done)
                    if let rating = analysis?.rating {
                        let color = toolsScoreColor(Int(rating.score))
                        HStack(spacing: 10) {
                            ToolsMeter(fraction: Double(rating.fraction), color: color).frame(minWidth: 32)
                            if rating.score >= 3 {
                                Image(systemName: "checkmark").font(.system(size: 12, weight: .bold)).foregroundStyle(Palette.success)
                            }
                            Text(rating.label).font(.kcLabel).foregroundStyle(color).lineLimit(1)
                            Text(Lp("tools_gen_bits", Int(rating.bits.rounded())))
                                .font(.geistMono(12, relativeTo: .caption))
                                .foregroundStyle(Palette.mute)
                                .lineLimit(1)
                        }
                    }
                }
                .padding(16)
            }
            if let analysis {
                crackTimes(analysis)
                findings(analysis.findings)
                riskCheck
            }
        }
        .task(id: typed) {
            let text = typed
            // A breach answer belongs to the password it was asked for.
            breachTask?.cancel()
            breachTask = nil
            breach = .idle
            if text.isEmpty {
                analysis = nil
                uses = nil
                return
            }
            try? await Task.sleep(nanoseconds: 120_000_000)
            if Task.isCancelled { return }
            let result = await Task.detached(priority: .userInitiated) { KeycoveCore.passwordAnalysis(password: text) }.value
            if Task.isCancelled { return }
            analysis = result
            // Opens every login to compare: off the main thread too.
            let count = await Task.detached(priority: .userInitiated) { KeycoveCore.passwordUseCount(password: text) }.value
            if !Task.isCancelled { uses = count }
        }
        .onDisappear { breachTask?.cancel() }
    }

    /// A small title over a section.
    private func sectionTitle(_ text: String) -> some View {
        Text(text).font(.kcLabel).foregroundStyle(Palette.mute)
    }

    /// "Time to crack": each attack on the left, how long it takes on the right.
    private func crackTimes(_ analysis: PasswordAnalysis) -> some View {
        Panel {
            VStack(alignment: .leading, spacing: 8) {
                sectionTitle(L("tools_gen_crack_title"))
                crackRow(L("tools_gen_crack_online"), analysis.crackOnline)
                crackRow(L("tools_gen_crack_slow"), analysis.crackOfflineSlow)
                crackRow(L("tools_gen_crack_fast"), analysis.crackOfflineFast)
            }
            .padding(16)
        }
    }

    private func crackRow(_ label: String, _ time: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Text(label).font(.kcCaption).foregroundStyle(Palette.dim).fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 8)
            Text(time)
                .font(.geistMono(13, relativeTo: .caption))
                .foregroundStyle(Palette.text)
                .multilineTextAlignment(.trailing)
        }
    }

    /// "What to improve": the core's findings as bullets, most important first.
    private func findings(_ list: [String]) -> some View {
        Panel {
            VStack(alignment: .leading, spacing: 8) {
                sectionTitle(L("tools_gen_findings_title"))
                if list.isEmpty {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Image(systemName: "checkmark").font(.system(size: 12, weight: .bold)).foregroundStyle(Palette.success)
                        Text(L("tools_gen_no_findings")).font(.kcCaption).foregroundStyle(Palette.dim)
                    }
                } else {
                    ForEach(Array(list.enumerated()), id: \.offset) { _, finding in
                        HStack(alignment: .firstTextBaseline, spacing: 8) {
                            Text("•").font(.kcCaption).foregroundStyle(Palette.warn)
                            Text(finding)
                                .font(.kcCaption)
                                .foregroundStyle(Palette.text)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                }
            }
            .padding(16)
        }
    }

    /// "Risk check": whether the vault already uses it (counted here), and known breaches (only on request).
    private var riskCheck: some View {
        Panel {
            VStack(alignment: .leading, spacing: 10) {
                sectionTitle(L("tools_gen_risk_title"))
                if let uses {
                    if uses > 0 {
                        statusLine(symbol: "exclamationmark.triangle.fill", text: Lp("tools_gen_reused", Int(uses)), color: Palette.warn)
                    } else {
                        statusLine(symbol: "checkmark", text: L("tools_gen_not_reused"), color: Palette.success)
                    }
                }
                ToolsSecondaryButton(
                    title: L("tools_gen_breach_check"), symbol: "globe", enabled: breach != .checking && !typed.isEmpty
                ) { checkBreaches() }
                Text(L("tools_gen_breach_privacy"))
                    .font(.kcCaption)
                    .foregroundStyle(Palette.mute)
                    .fixedSize(horizontal: false, vertical: true)
                breachResult
            }
            .padding(16)
        }
    }

    @ViewBuilder private var breachResult: some View {
        switch breach {
        case .idle:
            EmptyView()
        case .checking:
            ProgressView().frame(maxWidth: .infinity)
        case .found(let count):
            statusLine(symbol: "exclamationmark.octagon.fill", text: breachFoundText(count), color: Palette.danger)
        case .clear:
            statusLine(symbol: "checkmark.shield.fill", text: L("tools_gen_breach_clear"), color: Palette.success)
        case .failed(let reason):
            statusLine(symbol: "wifi.exclamationmark", text: L("tools_gen_breach_failed", reason), color: Palette.mute)
        }
    }

    private func statusLine(symbol: String, text: String, color: Color) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: symbol).font(.system(size: 12, weight: .semibold))
            Text(text).font(.kcCaption).fixedSize(horizontal: false, vertical: true)
        }
        .foregroundStyle(color)
    }

    /// "Seen 1,234,567 times in known data breaches": the plural picked by the count, its digits grouped.
    private func breachFoundText(_ count: UInt64) -> String {
        let number = Int(clamping: count)
        return Lp("tools_gen_breach_found", number)
            .replacingOccurrences(of: String(number), with: toolsNumber(Int64(clamping: count)))
    }

    /// Looks the typed password up in known breaches (only its hash's first five characters leave the phone), off the
    /// main thread; the answer is dropped if the password changed meanwhile.
    private func checkBreaches() {
        let text = typed
        guard !text.isEmpty, breach != .checking else { return }
        breach = .checking
        breachTask = Task {
            let outcome: BreachCheck
            do {
                let count = try await Task.detached(priority: .userInitiated) {
                    try KeycoveCore.passwordBreachCount(password: text)
                }.value
                outcome = count == 0 ? .clear : .found(count)
            } catch {
                // No network, a refused request, or no permission to go online.
                outcome = .failed(describe(error))
            }
            if Task.isCancelled || typed != text { return }
            breach = outcome
        }
    }
}
