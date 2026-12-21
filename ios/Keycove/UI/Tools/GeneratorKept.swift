// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import KeycoveCore

/// Generator history and templates, sealed in the vault and synced. Reloaded after changes,
/// unlock and sync merges (prefsChanged); emptied on lock.
@MainActor
final class GeneratorKept: ObservableObject {
    static let shared = GeneratorKept()

    /// Newest first; the core drops expired ones.
    @Published private(set) var history: [GeneratedPassword] = []
    @Published private(set) var templates: [GeneratorTemplate] = []
    /// Hours; 0 = off.
    @Published private(set) var hours: UInt32 = Session.settingChoices.generatorHistoryHours

    nonisolated static let hourChoices = Session.settingChoices.generatorHistoryChoices

    private init() {}

    func load() {
        guard KeycoveCore.isUnlocked() else {
            empty()
            return
        }
        history = (try? KeycoveCore.generatorHistory()) ?? []
        templates = (try? KeycoveCore.generatorTemplates()) ?? []
        hours = KeycoveCore.generatorHistoryHours()
    }

    /// No password stays in memory after lock.
    func empty() {
        history = []
        templates = []
    }

    /// No-op while off. A repeat of the newest only bumps its time.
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

    /// Off (0) also empties the history.
    func setHours(_ hours: UInt32) {
        edit { try KeycoveCore.setGeneratorHistoryHours(hours: hours) }
    }

    /// The core trims the name; the same name in any case overwrites. Throws: no name, too many.
    func saveTemplate(_ name: String, _ options: PasswordOptions) throws {
        _ = try KeycoveCore.saveGeneratorTemplate(name: name, options: options)
        CloudSync.shared.soon()
        load()
    }

    func deleteTemplate(_ id: String) {
        edit { try KeycoveCore.deleteGeneratorTemplate(id: id) }
    }

    /// Ignores symbol order.
    func matching(_ options: PasswordOptions) -> GeneratorTemplate? {
        guard !templates.isEmpty, let id = KeycoveCore.generatorTemplateMatching(options: options) else { return nil }
        return templates.first { $0.id == id }
    }

    /// Changes vault settings, schedules a sync, reloads.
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

struct GeneratorHistoryPanel: View {
    @ObservedObject private var kept = GeneratorKept.shared
    /// Each hides again after the Settings → Security delay.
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
            // Ticks so times advance and expired passwords drop.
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
                    // Fixed dot count hides the length too.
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

struct GeneratorTemplatesPanel: View {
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
