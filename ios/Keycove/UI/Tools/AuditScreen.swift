import SwiftUI
import KeycoveCore

private enum AuditFilter: String {
    case all, breached, weak, reused, missing2fa, old

    func keeps(_ issue: AuditIssue) -> Bool {
        switch self {
        case .all: return true
        case .breached: return issue.breached != nil
        case .weak: return issue.weak != nil
        case .reused: return issue.reusedWith > 0
        case .missing2fa: return issue.missing2fa
        case .old: return issue.oldDays != nil
        }
    }
}

/// The answers of the last breach check, kept while the app runs so a rescan (after fixing an item)
/// does not lose them. They are the public range lists, not passwords.
private enum BreachMemory {
    private static var vault: String?
    private static var ranges: [BreachRange]?

    static func current() -> [BreachRange]? {
        guard let ranges, let vault, vault == KeycoveCore.vaultId() else { return nil }
        return ranges
    }

    static func keep(_ list: [BreachRange]) {
        vault = KeycoveCore.vaultId()
        ranges = list
    }
}

private struct RangeFailure: LocalizedError {
    let code: Int
    var errorDescription: String? { "HTTP \(code)" }
}

private func validPrefix(_ prefix: String) -> Bool {
    prefix.count == 5 && prefix.allSatisfy { $0.isHexDigit }
}

/// One range from Have I Been Pwned, padded so its size says nothing about the prefix. Only the five
/// characters of the hash's start are sent.
private func fetchRange(_ prefix: String) async throws -> String {
    guard validPrefix(prefix), let url = URL(string: "https://api.pwnedpasswords.com/range/\(prefix)") else {
        throw RangeFailure(code: 0)
    }
    var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 15)
    request.setValue("true", forHTTPHeaderField: "Add-Padding")
    request.setValue("Keycove-iOS", forHTTPHeaderField: "User-Agent")
    let (data, response) = try await URLSession(configuration: .ephemeral).data(for: request)
    if let http = response as? HTTPURLResponse, http.statusCode != 200 { throw RangeFailure(code: http.statusCode) }
    return String(decoding: data, as: UTF8.self)
}

/// Every prefix, a few at a time; `onDone` counts finished ones.
private func fetchRanges(_ prefixes: [String], onDone: @MainActor @escaping (Int) -> Void) async throws -> [BreachRange] {
    var results: [BreachRange] = []
    var remaining = prefixes.makeIterator()
    var done = 0
    try await withThrowingTaskGroup(of: BreachRange.self) { group in
        for _ in 0..<min(6, prefixes.count) {
            guard let prefix = remaining.next() else { break }
            group.addTask { BreachRange(prefix: prefix, body: try await fetchRange(prefix)) }
        }
        while let range = try await group.next() {
            results.append(range)
            done += 1
            await onDone(done)
            if let prefix = remaining.next() {
                group.addTask { BreachRange(prefix: prefix, body: try await fetchRange(prefix)) }
            }
        }
    }
    return results
}

private func levelColor(_ level: String) -> Color {
    switch level {
    case "excellent", "good": return Palette.success
    case "needs_improvement": return Palette.warn
    default: return Palette.danger
    }
}

/// The security check: weak, reused, old, breached passwords; logins without 2FA.
@MainActor
struct AuditScreen: View {
    @EnvironmentObject private var session: Session
    @EnvironmentObject private var router: Router
    @Environment(\.look) private var look

    @State private var report: AuditReport?
    @State private var error: String?
    @State private var scanning = false
    @State private var checking = false
    @State private var asking = false
    @State private var progress = 0
    @State private var total = 0
    @State private var filter = AuditFilter.all
    @State private var breachTask: Task<Void, Never>?

    private func scan() async {
        scanning = true
        defer { scanning = false }
        let ranges = BreachMemory.current()
        do {
            report = try await session.work { try KeycoveCore.securityAudit(breaches: ranges) }
            error = nil
        } catch {
            self.error = L("tools_audit_scan_failed", describe(error))
        }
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
                let prefixes = try await session.work { try KeycoveCore.breachPrefixes() }
                total = prefixes.count
                let ranges = try await fetchRanges(prefixes) { done in progress = done }
                BreachMemory.keep(ranges)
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
                // No network, a refused request, or no permission to go online.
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
                AuditResults(report: report, filter: filter, onPick: { next in
                    filter = filter == next ? .all : next
                }, onOpen: { id in router.push(.detail(id)) })
            } else if scanning {
                ProgressView().tint(look.accent).frame(maxWidth: .infinity).padding(.top, 40)
            }
        }
        .scrollThumb()
        // Again whenever the list changes: an item fixed from here comes back corrected.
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
    let filter: AuditFilter
    let onPick: (AuditFilter) -> Void
    let onOpen: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            AuditTiles(report: report, selected: filter, onPick: onPick)
            let rows = report.items.filter(filter.keeps)
            if rows.isEmpty {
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
                // Each issue on its own card, drawn as it scrolls in: a vault with many issues opens at once.
                LazyVStack(spacing: homeRowGap) {
                    ForEach(rows, id: \.item.id) { issue in
                        IssueRow(issue: issue) { onOpen(issue.item.id) }
                    }
                }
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

/// The issue kinds as tiles, two to a row; a tap filters the list to one kind.
private struct AuditTiles: View {
    let report: AuditReport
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
            // What the chosen kind means, under the tiles rather than in each.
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

/// A kind of issue as a low tile: a plain icon, its name, how many. The chosen one takes the accent.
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
    let action: () -> Void
    @Environment(\.look) private var look

    var body: some View {
        let item = issue.item
        Button(action: action) {
            HStack(spacing: 12) {
                HomeItemBadge(item: item, size: 38)
                    .frame(width: item.kind == "card" && item.card != nil ? 38 * 1.55 : 38)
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
    }
}
