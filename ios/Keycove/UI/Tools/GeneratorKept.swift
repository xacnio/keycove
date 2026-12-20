import SwiftUI
import KeycoveCore

/// The generator's history and templates, kept in the vault (sealed, synced with it, the same on every device): what the
/// generator page and the editor's sheet show. Read again after every change here, when the vault opens, and after a sync
/// merged another device's (`SyncRoundReport.prefsChanged`); emptied when the vault locks.
@MainActor
final class GeneratorKept: ObservableObject {
    static let shared = GeneratorKept()

    /// Copied or used passwords, newest first; the core leaves out the expired ones (and all of them while it is off).
    @Published private(set) var history: [GeneratedPassword] = []
    /// The saved templates, by name.
    @Published private(set) var templates: [GeneratorTemplate] = []
    /// How long the history keeps a password, in hours; 0 = off.
    @Published private(set) var hours: UInt32 = Session.settingChoices.generatorHistoryHours

    /// The choices offered, in the order shown: 1 hour, 24 hours, 7 days, 30 days, off (0).
    nonisolated static let hourChoices = Session.settingChoices.generatorHistoryChoices

    private init() {}

    /// Reads the lists from the vault again; empty while it is locked.
    func load() {
        guard KeycoveCore.isUnlocked() else {
            empty()
            return
        }
        history = (try? KeycoveCore.generatorHistory()) ?? []
        templates = (try? KeycoveCore.generatorTemplates()) ?? []
        hours = KeycoveCore.generatorHistoryHours()
    }

    /// The vault locked: no password stays behind in memory.
    func empty() {
        history = []
        templates = []
    }

    /// A generated password was copied or used: it goes into the history (nothing while the history is off). A password
    /// equal to the newest one only moves that one's time.
    func remember(_ password: String) {
        guard !password.isEmpty else { return }
        edit(quiet: true) { try KeycoveCore.rememberGenerated(password: password) }
    }

    func forget(_ id: String) {
        edit { try KeycoveCore.forgetGenerated(id: id) }
    }

    func clearHistory() {
        edit { try KeycoveCore.clearGenerated() }
    }

    /// One of `hourChoices`; off (0) also empties the history.
    func setHours(_ hours: UInt32) {
        edit { try KeycoveCore.setGeneratorHistoryHours(hours: hours) }
    }

    /// Keeps `options` as a template called `name` (trimmed by the core; one of the same name in any case is
    /// overwritten). Throws the core's reason: no name, too many templates.
    func saveTemplate(_ name: String, _ options: PasswordOptions) throws {
        _ = try KeycoveCore.saveGeneratorTemplate(name: name, options: options)
        CloudSync.shared.soon()
        load()
    }

    func deleteTemplate(_ id: String) {
        edit { try KeycoveCore.deleteGeneratorTemplate(id: id) }
    }

    /// The template these options are (symbol order aside), if any.
    func matching(_ options: PasswordOptions) -> GeneratorTemplate? {
        guard !templates.isEmpty, let id = KeycoveCore.generatorTemplateMatching(options: options) else { return nil }
        return templates.first { $0.id == id }
    }

    /// A change to the vault's settings: the other devices learn it with the next sync, the lists are read again.
    private func edit(quiet: Bool = false, _ change: () throws -> Bool) {
        do {
            if try change() { CloudSync.shared.soon() }
        } catch {
            if !quiet { Toaster.shared.show(describe(error)) }
        }
        load()
    }
}

/// "24 hours", "Off": a history keeping time.
func generatorKeepLabel(_ hours: UInt32) -> String {
    switch hours {
    case 0: return L("tools_gen_history_keep_off")
    case 1: return L("tools_gen_history_keep_1h")
    case 24: return L("tools_gen_history_keep_24h")
    case 168: return L("tools_gen_history_keep_7d")
    case 720: return L("tools_gen_history_keep_30d")
    default: return "\(hours) h"
    }
}

/// The kinds of character on, in short: "a–z · A–Z · 0–9 · !@#".
func generatorCharactersSummary(_ options: PasswordOptions) -> String {
    var parts: [String] = []
    if options.lowercase { parts.append("a–z") }
    if options.uppercase { parts.append("A–Z") }
    if options.digits { parts.append("0–9") }
    if options.symbols { parts.append(String(options.symbolChars.prefix(3))) }
    return parts.joined(separator: " · ")
}

/// The generator's history: each password masked until tapped, to copy or remove; how long they are kept; clearing.
struct GeneratorHistoryPanel: View {
    @ObservedObject private var kept = GeneratorKept.shared
    /// The ids shown in clear; each hides again after the time set in Settings → Security.
    @State private var shown: Set<String> = []
    @Environment(\.look) private var look

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if !kept.history.isEmpty {
                Text(Lp("tools_gen_history_count", kept.history.count)).font(.kcLabel).foregroundStyle(Palette.mute)
            }
            Panel {
                if kept.history.isEmpty {
                    Text(L("tools_gen_history_empty"))
                        .font(.kcCallout)
                        .foregroundStyle(Palette.dim)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(16)
                } else {
                    ForEach(Array(kept.history.enumerated()), id: \.element.id) { index, entry in
                        if index > 0 { ToolsRule() }
                        row(entry)
                    }
                }
            }
            Text(L("tools_gen_history_keep")).font(.kcLabel).foregroundStyle(Palette.mute)
            ToolsFlow(spacing: 6) {
                ForEach(GeneratorKept.hourChoices, id: \.self) { hours in
                    ToolsChoice(text: generatorKeepLabel(hours), selected: kept.hours == hours) {
                        if kept.hours != hours { kept.setHours(hours) }
                    }
                }
            }
            if !kept.history.isEmpty {
                ToolsSecondaryButton(title: L("tools_gen_history_clear"), symbol: "trash", color: Palette.danger) {
                    shown = []
                    kept.clearHistory()
                }
            }
            Text(L("tools_gen_history_note")).font(.kcCaption).foregroundStyle(Palette.mute)
        }
        .task {
            // The times move on and expired passwords leave while the sheet is up.
            while !Task.isCancelled {
                kept.load()
                try? await Task.sleep(nanoseconds: 30_000_000_000)
            }
        }
    }

    private func row(_ entry: GeneratedPassword) -> some View {
        let open = shown.contains(entry.id)
        return HStack(spacing: 0) {
            Button { reveal(entry.id) } label: {
                VStack(alignment: .leading, spacing: 2) {
                    // Masked with a fixed number of dots, so the length doesn't show either.
                    Text(open ? entry.password : String(repeating: "•", count: 12))
                        .font(.geistMono(15))
                        .foregroundStyle(Palette.text)
                        .lineLimit(open ? 4 : 1)
                        .minimumScaleFactor(0.7)
                    Text(relativeTime(entry.atMs)).font(.kcCaption).foregroundStyle(Palette.mute)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.vertical, 10)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(open ? entry.password : L("show"))
            ItemIconButton(symbol: "doc.on.doc", color: look.accentText, label: L("copy")) {
                Clipboard.copy(entry.password, secret: true)
            }
            ItemIconButton(symbol: "trash", color: Palette.dim, label: L("remove")) {
                shown.remove(entry.id)
                kept.forget(entry.id)
            }
        }
        .padding(.leading, 16).padding(.trailing, 4)
    }

    private func reveal(_ id: String) {
        if shown.contains(id) {
            shown.remove(id)
            return
        }
        shown.insert(id)
        let seconds = Session.revealSeconds
        Task {
            try? await Task.sleep(nanoseconds: UInt64(seconds) * 1_000_000_000)
            shown.remove(id)
        }
    }
}

/// The saved templates: one tap applies one, the bin deletes it; the current choices are saved under a name.
struct GeneratorTemplatesPanel: View {
    /// The choices in use: the template they match is ticked, and they are what "Save as template" keeps.
    let options: PasswordOptions
    let onApply: (GeneratorTemplate) -> Void

    @ObservedObject private var kept = GeneratorKept.shared
    @State private var name = ""
    @State private var problem: String?
    @State private var saved = false
    @Environment(\.look) private var look

    private var trimmed: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        let selected = kept.matching(options)?.id
        let typed = Binding<String>(
            get: { name },
            set: { text in
                name = text
                problem = nil
                saved = false
            }
        )
        VStack(alignment: .leading, spacing: 12) {
            Panel {
                if kept.templates.isEmpty {
                    Text(L("tools_gen_templates_empty"))
                        .font(.kcCallout)
                        .foregroundStyle(Palette.dim)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(16)
                } else {
                    ForEach(Array(kept.templates.enumerated()), id: \.element.id) { index, template in
                        if index > 0 { ToolsRule() }
                        row(template, selected: template.id == selected)
                    }
                }
            }
            KcField(
                label: L("tools_gen_template_name"),
                text: typed,
                capitalization: .sentences,
                error: problem,
                submitLabel: .done,
                onSubmit: save
            )
            PrimaryButton(title: L("tools_gen_template_save"), enabled: !trimmed.isEmpty, action: save)
            if saved {
                HStack(spacing: 6) {
                    Image(systemName: "checkmark").font(.system(size: 12, weight: .bold))
                    Text(L("tools_gen_template_saved")).font(.kcCaption)
                }
                .foregroundStyle(Palette.success)
            }
        }
        .onAppear { kept.load() }
    }

    private func row(_ template: GeneratorTemplate, selected: Bool) -> some View {
        HStack(spacing: 0) {
            Button { onApply(template) } label: {
                HStack(spacing: 12) {
                    Image(systemName: selected ? "checkmark.circle.fill" : "circle")
                        .font(.system(size: 18))
                        .foregroundStyle(selected ? look.accentText : Palette.mute)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(template.name).font(.kcBody).foregroundStyle(Palette.text).lineLimit(1)
                        Text(String(template.options.length) + " · " + generatorCharactersSummary(template.options))
                            .font(.kcCaption)
                            .foregroundStyle(Palette.mute)
                            .lineLimit(1)
                    }
                    Spacer(minLength: 0)
                }
                .padding(.vertical, 10)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            ItemIconButton(symbol: "trash", color: Palette.dim, label: L("tools_gen_template_delete")) {
                kept.deleteTemplate(template.id)
            }
        }
        .padding(.leading, 16).padding(.trailing, 4)
    }

    private func save() {
        guard !trimmed.isEmpty else { return }
        do {
            try kept.saveTemplate(trimmed, options)
            name = ""
            problem = nil
            saved = true
        } catch let failure {
            problem = describe(failure)
            saved = false
        }
    }
}
