// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import KeycoveCore

private enum AuditFilter: String {
    case all, breached, weak, reused, old
    case missing2fa = "missing_2fa"
    /// Renewal reminders only, no issues.
    case renewal

    func keeps(_ issue: AuditIssue) -> Bool {
        KeycoveCore.auditIssueMatches(filter: rawValue, issue: issue)
    }
}

/// The core reports from worker threads; counts hop to main and may arrive out of order,
/// so the screen keeps the highest.
private final class BreachCounter: BreachProgress {
    private let onProgress: @MainActor @Sendable (Int, Int) -> Void

    init(_ onProgress: @escaping @MainActor @Sendable (Int, Int) -> Void) {
        self.onProgress = onProgress
    }

    func progress(finished: UInt32, total: UInt32) {
        let show = onProgress
        Task { @MainActor in show(Int(finished), Int(total)) }
    }
}

private func levelColor(_ level: String) -> Color {
    switch level {
    case "excellent", "good": return Palette.success
    case "needs_improvement": return Palette.warn
    default: return Palette.danger
    }
}

@MainActor
struct AuditScreen: View {
    @EnvironmentObject private var session: Session
    @EnvironmentObject private var router: Router
    @Environment(\.look) private var look

    @State private var report: AuditReport?
    @State private var renewals: [RenewalItem] = []
    @State private var error: String?
    @State private var scanning = false
    @State private var checking = false
    @State private var asking = false
    @State private var progress = 0
    @State private var total = 0
    @State private var filter: AuditFilter
    @State private var breachTask: Task<Void, Never>?

    /// `showingRenewals`: opened from a renewal notification.
    init(showingRenewals: Bool = false) {
        _filter = State(initialValue: showingRenewals ? .renewal : .all)
    }

    private func scan() async {
        scanning = true
        defer { scanning = false }
        // The library keeps the last breach answers per vault while running, so a rescan keeps them.
        // They're public range lists, not passwords.
        let ranges = KeycoveCore.auditBreaches()
        do {
            report = try await session.work { try KeycoveCore.securityAudit(breaches: ranges) }
            error = nil
        } catch {
            self.error = L("tools_audit_scan_failed", describe(error))
        }
        // Separate from the audit: it opens item secrets.
        let found = (try? await session.work { try KeycoveCore.renewals() }) ?? []
        renewals = found.filter { $0.renewal.state != "later" }
    }

    private func renewed(_ id: String) {
        guard markItemRenewed(id: id) else { return }
        renewals.removeAll { $0.item.id == id }
    }

    private func setIgnored(_ id: String, _ ignored: Bool) {
        do {
            try KeycoveCore.setAuditIgnored(id: id, ignored: ignored)
        } catch {
            Toaster.shared.show(describe(error))
            return
        }
        Toaster.shared.show(L(ignored ? "tools_audit_ignored_toast" : "tools_audit_unignored_toast"))
        session.reload()
        Task { await scan() }
    }

    private func checkBreaches() {
        guard !checking else { return }
        checking = true
        error = nil
        progress = 0
        total = 0
        breachTask = Task {
            defer { checking = false }
            do {
                let counter = BreachCounter { finished, all in
                    progress = max(progress, finished)
                    total = all
                }
                // k-anonymity check (first 5 hash chars, six ranges at a time) blocks on the network.
                // Leaving can't stop it; the library keeps the answer for the next audit.
                _ = try await session.work { try KeycoveCore.checkBreaches(progress: counter) }
                try Task.checkCancellation()
                await scan()
                if (report?.breached ?? 0) == 0 {
                    Toaster.shared.show(L("tools_audit_none_breached"))
                } else {
                    filter = .breached
                }
            } catch is CancellationError {
                return
            } catch let failed as KeycoveError {
                error = L("tools_audit_breach_failed", failed.text)
            } catch {
                self.error = L("tools_audit_breach_failed", error.localizedDescription)
            }
        }
    }

    var body: some View {
        ToolsForm(L("tools_audit_title")) {
            Text(L("tools_audit_local")).font(.kcCaption).foregroundStyle(Palette.onBackdropText).onBackdrop()
            if let report { ScoreCard(report: report) }
            HStack(spacing: 10) {
                ToolsSecondaryButton(
                    title: checking
                        ? (total > 0 ? L("tools_audit_checking_count", progress, total) : L("tools_audit_checking"))
                        : L("tools_audit_breach_button"),
                    symbol: "globe",
                    enabled: !checking && !scanning
                ) { asking = true }
                ToolsSecondaryButton(
                    title: L("tools_audit_rescan"), symbol: "arrow.clockwise", enabled: !checking && !scanning
                ) { Task { await scan() } }
                .fixedSize(horizontal: true, vertical: false)
            }
            Text(L(report?.breachChecked == true ? "tools_audit_breach_done" : "tools_audit_breach_note"))
                .font(.kcCaption).foregroundStyle(Palette.onBackdropText).onBackdrop()
            if let error { Banner(text: error, color: Palette.danger) }

            if let report {
                AuditResults(report: report, renewals: renewals, filter: filter, onPick: { next in
                    filter = filter == next ? .all : next
                }, onOpen: { id in router.push(.detail(id)) }, onRenewed: renewed, onIgnore: setIgnored)
            } else if scanning {
                ProgressView().tint(look.accent).frame(maxWidth: .infinity).padding(.top, 40)
            }
        }
        .scrollThumb()
        // Rescan on every list change so fixed items update.
        .task(id: session.all) { await scan() }
        .onDisappear { breachTask?.cancel() }
        .alert(L("tools_audit_breach_title"), isPresented: $asking) {
            Button(L("cancel"), role: .cancel) {}
            Button(L("tools_audit_breach_go")) { checkBreaches() }
        } message: {
            Text(L("tools_audit_breach_explain"))
        }
    }
}

private struct AuditResults: View {
    let report: AuditReport
    let renewals: [RenewalItem]
    let filter: AuditFilter
    let onPick: (AuditFilter) -> Void
    let onOpen: (String) -> Void
    let onRenewed: (String) -> Void
    let onIgnore: (String, Bool) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            AuditTiles(report: report, renewals: renewals.count, selected: filter, onPick: onPick)
            let rows = report.items.filter(filter.keeps)
            if filter == .renewal {
                // The tile's hint explains it.
                RenewalSection(renewals: renewals, explain: false, onOpen: onOpen, onRenewed: onRenewed)
            } else if rows.isEmpty {
                Panel {
                    VStack(spacing: 6) {
                        Image(systemName: "checkmark.shield").font(.system(size: 30)).foregroundStyle(Palette.success)
                        Text(L(report.checked == 0 ? "tools_audit_nothing_title" : "tools_audit_clean_title")).font(.kcHeadline)
                        Text(L(report.checked == 0 ? "tools_audit_nothing_text" : "tools_audit_clean_text"))
                            .font(.kcCaption).foregroundStyle(Palette.dim).multilineTextAlignment(.center)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 32).padding(.horizontal, 16)
                }
            } else {
                // Lazy so vaults with many issues open fast.
                LazyVStack(spacing: homeRowGap) {
                    ForEach(rows, id: \.item.id) { issue in
                        IssueRow(issue: issue, onIgnore: { onIgnore(issue.item.id, true) }) { onOpen(issue.item.id) }
                    }
                }
            }
            if filter == .all && !renewals.isEmpty {
                RenewalSection(renewals: renewals, explain: true, onOpen: onOpen, onRenewed: onRenewed)
                    .padding(.top, 6)
            }
            if filter == .all && !report.ignored.isEmpty {
                IgnoredSection(items: report.ignored, onOpen: onOpen, onUnignore: { onIgnore($0, false) })
                    .padding(.top, 6)
            }
        }
    }
}

private struct IgnoredSection: View {
    let items: [Item]
    let onOpen: (String) -> Void
    let onUnignore: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: homeRowGap) {
            SectionLabel(L("tools_audit_ignored_section"))
            Text(L("tools_audit_ignored_text"))
                .font(.kcCaption).foregroundStyle(Palette.onBackdropText).onBackdrop()
                .padding(.horizontal, 4).padding(.bottom, 4)
            ForEach(items, id: \.id) { item in
                HStack(spacing: 4) {
                    Button { onOpen(item.id) } label: {
                        HStack(spacing: 12) {
                            HomeItemBadge(item: item, size: 38)
                                .frame(width: 38)
                            VStack(alignment: .leading, spacing: 0) {
                                Text(item.title.isEmpty ? L("untitled") : item.title)
                                    .font(.kcBodyMedium).foregroundStyle(Palette.text).lineLimit(1)
                                if !item.subtitle.trimmingCharacters(in: .whitespaces).isEmpty {
                                    Text(item.subtitle).font(.kcCaption).foregroundStyle(Palette.dim).lineLimit(1)
                                }
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                        }
                        .padding(.leading, 14).padding(.vertical, 12)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(HomeRowButtonStyle())
                    QuietButton(L("tools_audit_unignore")) { onUnignore(item.id) }
                        .padding(.trailing, 8)
                }
                .homeRowCard()
            }
        }
    }
}

private struct ScoreCard: View {
    let report: AuditReport

    var body: some View {
        let color = levelColor(report.scoreLevel)
        Panel {
            HStack(spacing: 18) {
                ZStack {
                    Circle().stroke(Palette.line, lineWidth: 6)
                    Circle()
                        .trim(from: 0, to: CGFloat(report.score) / 100)
                        .stroke(color, style: StrokeStyle(lineWidth: 6, lineCap: .round))
                        .rotationEffect(.degrees(-90))
                    VStack(spacing: 0) {
                        Text(String(report.score)).font(.geistMono(26)).fontWeight(.bold)
                        Text("/ 100").font(.geist(10, relativeTo: .caption2)).foregroundStyle(Palette.dim)
                    }
                }
                .frame(width: 84, height: 84)
                VStack(alignment: .leading, spacing: 4) {
                    Text(report.scoreLabel).font(.kcTitle).foregroundStyle(color)
                    Text(Lp("tools_audit_scanned", Int(report.checked)) + " · " + Lp("tools_audit_attention", report.items.count))
                        .font(.kcCallout).foregroundStyle(Palette.dim)
                }
                Spacer(minLength: 0)
            }
            .padding(18)
        }
    }
}

private struct TileSpec: Identifiable {
    let filter: AuditFilter
    let symbol: String
    let color: Color
    let count: Int
    let label: String
    let hint: String
    var id: String { filter.rawValue }
}

private struct AuditTiles: View {
    let report: AuditReport
    let renewals: Int
    let selected: AuditFilter
    let onPick: (AuditFilter) -> Void
    @Environment(\.look) private var look

    private var tiles: [TileSpec] {
        var list: [TileSpec] = []
        if report.breachChecked {
            list.append(TileSpec(filter: .breached, symbol: "globe", color: Palette.danger, count: Int(report.breached),
                                 label: L("tools_audit_breached"), hint: L("tools_audit_breached_hint")))
        }
        list.append(TileSpec(filter: .weak, symbol: "shield", color: Palette.danger, count: Int(report.weak),
                             label: L("tools_audit_weak"), hint: L("tools_audit_weak_hint")))
        list.append(TileSpec(filter: .reused, symbol: "doc.on.doc", color: Palette.warn, count: Int(report.reused),
                             label: L("tools_audit_reused"), hint: L("tools_audit_reused_hint")))
        list.append(TileSpec(filter: .missing2fa, symbol: "timer", color: look.accentText, count: Int(report.missing2fa),
                             label: L("tools_audit_2fa"), hint: L("tools_audit_2fa_hint")))
        list.append(TileSpec(filter: .old, symbol: "clock.arrow.circlepath", color: Palette.dim, count: Int(report.old),
                             label: L("tools_audit_old"), hint: L("tools_audit_old_hint")))
        list.append(TileSpec(filter: .renewal, symbol: "clock.badge.exclamationmark", color: Palette.warn, count: renewals,
                             label: L("renewal_section"), hint: L("renewal_section_text")))
        return list
    }

    var body: some View {
        let tiles = self.tiles
        VStack(alignment: .leading, spacing: 8) {
            LazyVGrid(columns: [GridItem(.flexible(), spacing: 10), GridItem(.flexible(), spacing: 10)], spacing: 10) {
                ForEach(tiles) { tile in
                    AuditTile(tile: tile, on: selected == tile.filter) { onPick(tile.filter) }
                }
            }
            // Explanation under the tiles rather than in each.
            if let picked = tiles.first(where: { $0.filter == selected }) {
                Text(picked.hint)
                    .font(.kcCaption)
                    .foregroundStyle(Palette.onBackdropText)
                    .onBackdrop()
                    .padding(.horizontal, 4)
            }
        }
    }
}

private struct AuditTile: View {
    let tile: TileSpec
    let on: Bool
    let action: () -> Void
    @Environment(\.look) private var look

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 14, style: .continuous)
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: tile.symbol)
                    .font(.system(size: 19))
                    .foregroundStyle(on ? look.accentText : Palette.dim)
                    .frame(width: 26)
                Text(tile.label)
                    .font(.geist(15, .semibold))
                    .foregroundStyle(Palette.text)
                    .lineLimit(1)
                    .minimumScaleFactor(0.85)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Text(String(tile.count))
                    .font(.geistMono(15))
                    .foregroundStyle(tile.count == 0 ? Palette.dim : (on ? look.accentText : tile.color))
                    .fixedSize()
            }
            .padding(.horizontal, 12)
            .frame(maxWidth: .infinity, minHeight: 54)
            .glass(shape, tint: on ? look.accent : nil)
            .overlay(shape.strokeBorder(on ? look.accent.opacity(0.55) : Color.clear, lineWidth: 1))
            .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

private struct IssueRow: View {
    let issue: AuditIssue
    let onIgnore: () -> Void
    let action: () -> Void
    @Environment(\.look) private var look

    /// When the oldest problem was first found (the audit stamps each).
    private var since: String? {
        let found = [issue.breachedSince, issue.weakSince, issue.reusedSince].compactMap { $0 }
        guard let first = found.min() else { return nil }
        let date = Date(timeIntervalSince1970: TimeInterval(first) / 1000)
        return date.formatted(date: .abbreviated, time: .omitted)
    }

    var body: some View {
        let item = issue.item
        Button(action: action) {
            HStack(spacing: 12) {
                HomeItemBadge(item: item, size: 38)
                    .frame(width: 38)
                VStack(alignment: .leading, spacing: 6) {
                    VStack(alignment: .leading, spacing: 0) {
                        Text(item.title.isEmpty ? L("untitled") : item.title)
                            .font(.kcBodyMedium).foregroundStyle(Palette.text).lineLimit(1)
                        if !item.subtitle.trimmingCharacters(in: .whitespaces).isEmpty {
                            Text(item.subtitle).font(.kcCaption).foregroundStyle(Palette.dim).lineLimit(1)
                        }
                    }
                    ToolsFlow(spacing: 5) {
                        if let count = issue.breached {
                            ToolsChip(text: L("tools_audit_chip_breached", toolsNumber(Int64(count))), color: Palette.danger)
                        }
                        if let level = issue.weak {
                            ToolsChip(text: L(level == 0 ? "strength_very_weak" : "strength_weak"), color: Palette.danger)
                        }
                        if issue.reusedWith > 0 {
                            ToolsChip(text: Lp("tools_audit_chip_reused", Int(issue.reusedWith)), color: Palette.warn)
                        }
                        if issue.missing2fa {
                            ToolsChip(text: L("tools_audit_chip_2fa"), color: look.accentText)
                        }
                        if let days = issue.oldDays {
                            ToolsChip(text: Lp("tools_audit_chip_years", max(Int(days / 365), 1)), color: Palette.dim)
                        }
                    }
                    if let since {
                        Text(L("tools_audit_found_since", since)).font(.kcCaption).foregroundStyle(Palette.mute)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Image(systemName: "chevron.right")
                    .font(.system(size: 14, weight: .semibold)).foregroundStyle(look.accentText)
                    .accessibilityLabel(L("tools_audit_fix"))
            }
            .padding(.horizontal, 14).padding(.vertical, 12)
            .contentShape(Rectangle())
        }
        .buttonStyle(HomeRowButtonStyle())
        .homeRowCard()
        .contextMenu {
            Button(action: onIgnore) { Label(L("tools_audit_ignore"), systemImage: "eye.slash") }
        }
    }
}

private struct RenewalSection: View {
    let renewals: [RenewalItem]
    /// False when its tile, which explains it, is picked.
    let explain: Bool
    let onOpen: (String) -> Void
    let onRenewed: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: homeRowGap) {
            if explain {
                SectionLabel(L("renewal_section"))
                Text(L("renewal_section_text"))
                    .font(.kcCaption).foregroundStyle(Palette.onBackdropText).onBackdrop()
                    .padding(.horizontal, 4).padding(.bottom, 4)
            }
            if renewals.isEmpty {
                Panel {
                    HStack(spacing: 10) {
                        Image(systemName: "checkmark.circle").font(.system(size: 17)).foregroundStyle(Palette.success)
                        Text(L("renewal_none")).font(.kcCallout).foregroundStyle(Palette.dim)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .padding(.horizontal, 14).padding(.vertical, 14)
                }
            } else {
                ForEach(renewals, id: \.item.id) { found in
                    RenewalIssueRow(found: found, onOpen: { onOpen(found.item.id) }, onRenewed: { onRenewed(found.item.id) })
                }
            }
        }
    }
}

private struct RenewalIssueRow: View {
    let found: RenewalItem
    let onOpen: () -> Void
    let onRenewed: () -> Void

    var body: some View {
        let item = found.item
        HStack(spacing: 4) {
            Button(action: onOpen) {
                HStack(spacing: 12) {
                    HomeItemBadge(item: item, size: 38)
                        .frame(width: 38)
                    VStack(alignment: .leading, spacing: 6) {
                        VStack(alignment: .leading, spacing: 0) {
                            Text(item.title.isEmpty ? L("untitled") : item.title)
                                .font(.kcBodyMedium).foregroundStyle(Palette.text).lineLimit(1)
                            if !item.subtitle.trimmingCharacters(in: .whitespaces).isEmpty {
                                Text(item.subtitle).font(.kcCaption).foregroundStyle(Palette.dim).lineLimit(1)
                            }
                        }
                        ToolsChip(text: renewalText(found.renewal), color: renewalColor(found.renewal.state))
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.leading, 14).padding(.vertical, 12)
                .contentShape(Rectangle())
            }
            .buttonStyle(HomeRowButtonStyle())
            QuietButton(L("renewal_mark"), action: onRenewed)
                .padding(.trailing, 8)
        }
        .homeRowCard()
    }
}
