import SwiftUI
import KeycoveCore

/// What the breach check found for one address. `nil` breaches: it couldn't be checked.
private struct EmailOutcome {
    let breaches: [BreachInfo]?
}

/// The answers of the checks so far, as the library keeps them while the app runs and the same vault is open
/// (`emailResults`), so a check stopped by the hourly limit goes on later from where it stopped.
@MainActor
private final class EmailChecks: ObservableObject {
    static let shared = EmailChecks()

    @Published private(set) var results: [String: EmailOutcome] = [:]

    /// Reads the answers again (after each address, and when the screen shows: another vault starts empty).
    func refresh() {
        var next: [String: EmailOutcome] = [:]
        for result in KeycoveCore.emailResults() { next[result.address] = EmailOutcome(breaches: result.breaches) }
        if next.count != results.count || next.contains(where: { results[$0.key]?.breaches != $0.value.breaches }) {
            results = next
        }
    }
}

/// Told by the library after each address of a check (on the check's thread); asks it to stop once the screen is gone.
private final class EmailRunProgress: EmailProgress, @unchecked Sendable {
    private let lock = NSLock()
    private var stopped = false
    private let report: (Int, Int) -> Void

    /// `report(done, total)` runs on the check's thread.
    init(report: @escaping (Int, Int) -> Void) {
        self.report = report
    }

    func stop() {
        lock.lock()
        stopped = true
        lock.unlock()
    }

    func checked(address: String, done: UInt32, total: UInt32) -> Bool {
        report(Int(done), Int(total))
        lock.lock()
        defer { lock.unlock() }
        return !stopped
    }
}

/// Every email address in the vault, the items using each, and (when asked) their breaches.
@MainActor
struct EmailsScreen: View {
    @EnvironmentObject private var session: Session
    @EnvironmentObject private var router: Router
    @ObservedObject private var checks = EmailChecks.shared
    @Environment(\.look) private var look

    @State private var list: [EmailEntry]?
    @State private var error: String?
    @State private var loading = false
    @State private var checking = false
    @State private var progress = (done: 0, total: 0)
    @State private var asking: [String]?
    @State private var expanded: Set<String> = []
    /// The check under way, to stop when the screen goes.
    @State private var running: EmailRunProgress?

    private func load() async {
        loading = true
        defer { loading = false }
        do {
            list = try await session.work { try KeycoveCore.emailAddresses() }
            error = nil
        } catch {
            self.error = L("tools_emails_load_failed", describe(error))
        }
    }

    /// Checks `addresses` by the library's loop (`emailCheckRun`): one at a time with the pause XposedOrNot's free tier
    /// asks for, stopping at its limit (the wait it gives, at most a day). Each address itself is sent: there is no hashed
    /// lookup for emails.
    private func check(_ addresses: [String]) {
        guard !checking, !addresses.isEmpty else { return }
        checking = true
        error = nil
        progress = (0, addresses.count)
        let checks = self.checks
        let tracker = EmailRunProgress { done, total in
            Task { @MainActor in
                progress = (done, total)
                checks.refresh()
            }
        }
        running = tracker
        Task {
            // Blocks on the network and between addresses: off the main thread.
            let run = await Task.detached(priority: .userInitiated) {
                KeycoveCore.emailCheckRun(addresses: addresses, progress: tracker)
            }.value
            checking = false
            running = nil
            checks.refresh()
            // The core's words, translated and with their plurals, shown as they are: a problem (XposedOrNot's limit
            // and its wait, an address that couldn't be checked) where errors go; "none of your addresses…" as a toast.
            // Anything else says what the list shows already.
            if run.problem, let message = run.message {
                error = message
            } else if run.noneFound, let message = run.message {
                Toaster.shared.show(message)
            }
        }
    }

    var body: some View {
        let shown = list ?? []
        let results = checks.results
        // Never asked about, or couldn't be checked: "Check the rest"; none left: "Check again" with all of them.
        let unchecked = KeycoveCore.emailRemaining(addresses: shown.map(\.address))
        let checked = shown.count - unchecked.count
        let breached = shown.filter { !(results[$0.address]?.breaches ?? []).isEmpty }.count
        ToolsForm(L("tools_emails_title")) {
            Text(L("tools_emails_intro")).font(.kcCaption).foregroundStyle(Palette.mute)
            if !shown.isEmpty {
                HStack(spacing: 10) {
                    ToolsSecondaryButton(
                        title: checking
                            ? L("tools_audit_checking_count", progress.done, progress.total)
                            : (checked > 0 && !unchecked.isEmpty
                                ? L("tools_emails_check_rest", unchecked.count)
                                : (checked > 0 ? L("tools_emails_check_again") : L("tools_audit_breach_button"))),
                        symbol: "globe",
                        enabled: !checking && !loading
                    ) { asking = unchecked.isEmpty ? shown.map(\.address) : unchecked }
                    ToolsSecondaryButton(
                        title: L("tools_audit_rescan"), symbol: "arrow.clockwise", enabled: !checking && !loading
                    ) { Task { await load() } }
                    .fixedSize(horizontal: true, vertical: false)
                }
            }
            HStack(spacing: 4) {
                Text(L("tools_emails_credit")).font(.kcCaption).foregroundStyle(Palette.mute)
                if let url = URL(string: "https://xposedornot.com") {
                    Link("XposedOrNot", destination: url).font(.kcCaption).foregroundStyle(look.accentText)
                }
            }
            if let error { Banner(text: error, color: Palette.danger) }
            if checked > 0 {
                Text(breached == 0
                    ? Lp("tools_emails_checked_clean", checked)
                    : toolsPlural("tools_emails_checked_found", checked, breached))
                    .font(.kcCallout)
                    .foregroundStyle(breached == 0 ? Palette.success : Palette.danger)
            }

            if let current = list {
                Panel {
                    if current.isEmpty {
                        VStack(spacing: 6) {
                            Image(systemName: "envelope").font(.system(size: 30)).foregroundStyle(Palette.mute)
                            Text(L("tools_emails_empty_title")).font(.kcHeadline)
                            Text(L("tools_emails_empty_text"))
                                .font(.kcCaption).foregroundStyle(Palette.mute).multilineTextAlignment(.center)
                        }
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 32).padding(.horizontal, 16)
                    } else {
                        ForEach(Array(current.enumerated()), id: \.element.address) { index, entry in
                            if index > 0 { ToolsRule() }
                            EmailRow(
                                entry: entry,
                                outcome: results[entry.address],
                                open: expanded.contains(entry.address),
                                onToggle: {
                                    if expanded.contains(entry.address) {
                                        expanded.remove(entry.address)
                                    } else {
                                        expanded.insert(entry.address)
                                    }
                                },
                                onCopy: { Clipboard.copy(entry.address, secret: false) },
                                onCheck: { if !checking { asking = [entry.address] } },
                                onOpen: { id in router.push(.detail(id)) }
                            )
                        }
                    }
                }
            } else if loading {
                ProgressView().tint(look.accent).frame(maxWidth: .infinity).padding(.top, 40)
            }
        }
        .task(id: session.all) { await load() }
        .onAppear { checks.refresh() }
        .onDisappear { running?.stop() }
        .alert(
            L("tools_emails_breach_title"),
            isPresented: Binding(get: { asking != nil }, set: { if !$0 { asking = nil } }),
            presenting: asking
        ) { addresses in
            Button(L("cancel"), role: .cancel) { asking = nil }
            Button(L("tools_audit_breach_go")) {
                asking = nil
                check(addresses)
            }
        } message: { _ in
            Text(L("tools_emails_breach_explain"))
        }
    }
}

private struct EmailRow: View {
    let entry: EmailEntry
    let outcome: EmailOutcome?
    let open: Bool
    let onToggle: () -> Void
    let onCopy: () -> Void
    let onCheck: () -> Void
    let onOpen: (String) -> Void
    @Environment(\.look) private var look

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                HStack(spacing: 10) {
                    Image(systemName: "envelope")
                        .font(.system(size: 18)).foregroundStyle(look.accentText)
                        .frame(width: 38, height: 38)
                        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(look.accentText.opacity(0.12)))
                    VStack(alignment: .leading, spacing: 4) {
                        Text(entry.address).font(.kcBodyMedium).foregroundStyle(Palette.text).lineLimit(2)
                        ToolsFlow(spacing: 6) {
                            Text(Lp("tools_emails_used_in", entry.uses.count)).font(.kcCaption).foregroundStyle(Palette.mute)
                            if let outcome {
                                if let breaches = outcome.breaches {
                                    if breaches.isEmpty {
                                        ToolsChip(text: L("tools_emails_clean"), color: Palette.success)
                                    } else {
                                        ToolsChip(text: Lp("tools_emails_breaches", breaches.count), color: Palette.danger)
                                    }
                                } else {
                                    ToolsChip(text: L("tools_emails_failed"), color: Palette.warn)
                                }
                            }
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    Image(systemName: open ? "chevron.up" : "chevron.down")
                        .font(.system(size: 13, weight: .semibold)).foregroundStyle(Palette.mute)
                }
                .contentShape(Rectangle())
                .onTapGesture(perform: onToggle)
                Button(action: onCopy) {
                    Image(systemName: "doc.on.doc").font(.system(size: 16)).foregroundStyle(Palette.dim).frame(width: 36, height: 40)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(L("copy"))
                Button(action: onCheck) {
                    Image(systemName: "globe").font(.system(size: 16)).foregroundStyle(Palette.dim).frame(width: 36, height: 40)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(L("tools_audit_breach_button"))
            }
            .padding(.leading, 14).padding(.trailing, 6).padding(.vertical, 10)

            if open {
                VStack(alignment: .leading, spacing: 8) {
                    Text(L("tools_emails_used_in_title")).font(.kcLabel).foregroundStyle(Palette.mute)
                    ForEach(Array(entry.uses.enumerated()), id: \.offset) { _, used in
                        Button { onOpen(used.item.id) } label: {
                            HStack(spacing: 10) {
                                ItemTile(item: used.item, size: 30)
                                Text(used.item.title.isEmpty ? L("untitled") : used.item.title)
                                    .font(.kcCallout).foregroundStyle(Palette.text).lineLimit(1)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                Text(used.place).font(.kcCaption).foregroundStyle(Palette.mute)
                                Image(systemName: "chevron.right").font(.system(size: 12, weight: .semibold)).foregroundStyle(Palette.mute)
                            }
                            .padding(.vertical, 4)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                    if let breaches = outcome?.breaches, !breaches.isEmpty {
                        Text(L("tools_emails_known_breaches")).font(.kcLabel).foregroundStyle(Palette.mute)
                        ForEach(Array(breaches.enumerated()), id: \.offset) { _, breach in
                            EmailBreachCard(breach: breach)
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 14).padding(.bottom, 12)
            }
        }
    }
}

private struct EmailBreachCard: View {
    let breach: BreachInfo

    private var facts: [String] {
        var list: [String] = []
        if !breach.domain.trimmingCharacters(in: .whitespaces).isEmpty { list.append(breach.domain) }
        if !breach.year.trimmingCharacters(in: .whitespaces).isEmpty { list.append(breach.year) }
        if breach.records > 0 {
            let count = Int64(min(breach.records, UInt64(Int64.max)))
            let number = toolsNumber(count)
            list.append(L(count == 1 ? "ios_emails_accounts_one" : "ios_emails_accounts_other", number))
        }
        return list
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 10, style: .continuous)
        VStack(alignment: .leading, spacing: 4) {
            ToolsFlow(spacing: 8) {
                Text(breach.name).font(.kcBodyMedium).foregroundStyle(Palette.text)
                if breach.passwordsReadable {
                    ToolsChip(text: L("tools_emails_passwords_readable"), color: Palette.danger)
                }
            }
            if !facts.isEmpty {
                Text(facts.joined(separator: " · ")).font(.kcCaption).foregroundStyle(Palette.mute)
            }
            if !breach.data.isEmpty {
                Text(L("tools_emails_leaked", breach.data.joined(separator: ", ")))
                    .font(.kcCaption).foregroundStyle(Palette.dim)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 12).padding(.vertical, 10)
        .background(shape.fill(Palette.danger.opacity(0.06)))
        .overlay(shape.stroke(Palette.danger.opacity(0.25), lineWidth: 1))
    }
}
