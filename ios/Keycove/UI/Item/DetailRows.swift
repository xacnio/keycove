import SwiftUI
import UIKit
import KeycoveCore

// The rows of an item's page (Android's `Detail.kt`), each drawn by its style.

/// Opens an address, a mail or phone app, or a connection in whatever app takes it.
@MainActor
func detailOpen(_ text: String) {
    guard let url = URL(string: text) else { return }
    UIApplication.shared.open(url)
}

/// A row: its label over its value, buttons at the end; tapping it copies when `onTap` is set.
struct DetailRowShell<Buttons: View, Content: View>: View {
    let label: String
    var onTap: (() -> Void)?
    private let buttons: Buttons
    private let content: Content

    init(
        _ label: String,
        onTap: (() -> Void)? = nil,
        @ViewBuilder buttons: () -> Buttons,
        @ViewBuilder content: () -> Content
    ) {
        self.label = label
        self.onTap = onTap
        self.buttons = buttons()
        self.content = content()
    }

    var body: some View {
        HStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 3) {
                Text(label).font(.kcLabel).foregroundStyle(Palette.mute)
                content
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            buttons
        }
        .padding(.leading, 16).padding(.trailing, 4).padding(.vertical, 10)
        .frame(minHeight: 60)
        .contentShape(Rectangle())
        .onTapGesture { onTap?() }
    }
}

extension DetailRowShell where Buttons == EmptyView {
    init(_ label: String, onTap: (() -> Void)? = nil, @ViewBuilder content: () -> Content) {
        self.init(label, onTap: onTap, buttons: { EmptyView() }, content: content)
    }
}

private struct DetailCopyButton: View {
    let action: () -> Void
    @Environment(\.look) private var look

    var body: some View {
        ItemIconButton(symbol: "doc.on.doc", color: look.accentText, label: L("copy"), action: action)
    }
}

private struct DetailRevealButton: View {
    let shown: Bool
    let action: () -> Void

    var body: some View {
        ItemIconButton(symbol: shown ? "eye.slash" : "eye", label: L(shown ? "hide" : "show"), action: action)
    }
}

/// The bullets a hidden value shows as.
private struct DetailDots: View {
    var count = 10

    var body: some View {
        Text(String(repeating: "•", count: min(max(count, 6), 14)))
            .font(.geistMono(17)).foregroundStyle(Palette.dim)
    }
}

// MARK: - A row by its style

/// One of `ItemFull.rows`, drawn by its style.
struct DetailFieldRow: View {
    let field: Field
    let full: ItemFull
    @ObservedObject var context: DetailContext
    @Environment(\.look) private var look

    var body: some View {
        let key = field.key
        let shown = context.isRevealed(key)
        let secret = field.hidden || field.style == "password" || field.style == "secret_block"
        let copy: () -> Void = { context.copy(field.value, secret: secret) }
        let copyClick: (() -> Void)? = field.copyable ? copy : nil
        let mono = field.mono || field.style == "mono"

        if field.style == "secret_block" {
            SecretBlockRow(field: field, full: full, context: context)
        } else if field.style == "password" || field.hidden {
            DetailRowShell(field.label, onTap: copyClick, buttons: {
                DetailRevealButton(shown: shown) { context.toggle(key) }
                if field.copyable { DetailCopyButton(action: copy) }
            }, content: {
                if shown {
                    Text(field.value).font(.geistMono(17)).foregroundStyle(Palette.text).textSelection(.enabled)
                } else {
                    DetailDots(count: field.value.count)
                }
                if key == "password", let strength = full.passwordStrength {
                    StrengthBar(level: Int(strength)).padding(.top, 8).padding(.trailing, 8)
                }
            })
        } else if field.style == "lines" {
            let lines = field.value.split(whereSeparator: { $0.isNewline })
                .map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
            VStack(alignment: .leading, spacing: 0) {
                Text(field.label).font(.kcLabel).foregroundStyle(Palette.mute)
                ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                    HStack(spacing: 0) {
                        Text(line).font(.geistMono(14)).foregroundStyle(Palette.text)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        if field.copyable { DetailCopyButton { context.copy(line, secret: false) } }
                    }
                    .frame(minHeight: 44)
                    .contentShape(Rectangle())
                    .onTapGesture { if field.copyable { context.copy(line, secret: false) } }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.leading, 16).padding(.trailing, 4).padding(.top, 10).padding(.bottom, 6)
        } else if field.style == "pem" {
            DetailRowShell(field.label, onTap: copyClick, buttons: {
                if key == "value.certificate", let chain = full.fullchain {
                    ItemIconButton(symbol: "arrow.down.to.line", label: L("itm_save_file")) {
                        context.saveFile(name: "fullchain.pem", text: chain)
                    }
                }
                if field.copyable { DetailCopyButton(action: copy) }
            }, content: {
                Text(field.display).font(.kcCallout).foregroundStyle(Palette.dim)
                if key == "value.certificate", let chain = full.fullchain {
                    QuietButton(L("itm_full_chain")) { context.copy(chain, secret: false) }
                }
            })
        } else if field.style == "qr" {
            WifiQrRow(field: field, context: context)
        } else if field.style == "url" {
            DetailRowShell(field.label, onTap: copyClick, buttons: {
                ItemIconButton(symbol: "arrow.up.right.square", label: L("open")) { detailOpen(withScheme(field.value.trimmingCharacters(in: .whitespaces))) }
                if field.copyable { DetailCopyButton(action: copy) }
            }, content: {
                Text(field.display).font(.kcBody).foregroundStyle(look.accentText)
            })
        } else if field.style == "email" || field.style == "phone" {
            let email = field.style == "email"
            DetailRowShell(field.label, onTap: copyClick, buttons: {
                ItemIconButton(
                    symbol: email ? "envelope" : "phone",
                    label: L(email ? "itm_send_email" : "itm_call")
                ) {
                    let target = email ? field.value.trimmingCharacters(in: .whitespaces) : field.value.filter { "+0123456789*#,;".contains($0) }
                    detailOpen((email ? "mailto:" : "tel:") + target)
                }
                if field.copyable { DetailCopyButton(action: copy) }
            }, content: {
                Text(field.display).font(.kcBody).foregroundStyle(Palette.text)
            })
        } else if key == "connection" {
            let protocolKey = full.input.values.first { $0.key == "protocol" }?.value ?? ""
            DetailRowShell(field.label, onTap: copyClick, buttons: {
                if ["ssh", "sftp", "telnet"].contains(protocolKey) {
                    ItemIconButton(symbol: "arrow.up.right.square", label: L("itm_connect")) {
                        detailOpen(connectionUri(full: full, protocolKey: protocolKey))
                    }
                }
                if field.copyable { DetailCopyButton(action: copy) }
            }, content: {
                Text(field.display).font(.geistMono(14)).foregroundStyle(Palette.text)
            })
        } else if key == "value.fingerprint" {
            DetailRowShell(field.label, onTap: copyClick, buttons: {
                if field.copyable { DetailCopyButton(action: copy) }
            }, content: {
                if let type = full.ssh?.keyType, !type.isEmpty {
                    StatusChip(text: type, color: look.accentText, symbol: "key").padding(.bottom, 6)
                }
                Text(field.value).font(.geistMono(13)).foregroundStyle(Palette.dim)
            })
        } else if key == "key_type" || key == "cert.status" {
            DetailRowShell(field.label) {
                Text(field.display).font(.kcCallout).foregroundStyle(Palette.warn)
            }
        } else {
            DetailRowShell(field.label, onTap: copyClick, buttons: {
                if field.copyable { DetailCopyButton(action: copy) }
            }, content: {
                Text(field.display)
                    .font(mono ? .geistMono(14) : .kcBody)
                    .foregroundStyle(field.style == "multiline" && mono ? Palette.dim : Palette.text)
            })
        }
    }
}

/// `ssh://user@host:port` for an SSH app (Termius and the like).
private func connectionUri(full: ItemFull, protocolKey: String) -> String {
    var values: [String: String] = [:]
    for named in full.input.values { values[named.key] = named.value }
    let host = (values["host"] ?? "").trimmingCharacters(in: .whitespaces)
    let port = (values["port"] ?? "").trimmingCharacters(in: .whitespaces)
    let user = full.input.username.trimmingCharacters(in: .whitespaces)
    var text = protocolKey + "://"
    if !user.isEmpty { text += (user.addingPercentEncoding(withAllowedCharacters: .urlUserAllowed) ?? user) + "@" }
    text += host
    if !port.isEmpty { text += ":" + port }
    return text
}

// MARK: - Secret blocks

/// A private key, licence key, recovery phrase or JSON key: hidden, then whole when asked for.
private struct SecretBlockRow: View {
    let field: Field
    let full: ItemFull
    @ObservedObject var context: DetailContext
    @Environment(\.look) private var look

    var body: some View {
        let shown = context.isRevealed(field.key)
        let seed = field.key == "value.seed"
        let copy: () -> Void = { context.copy(field.value, secret: true) }
        // What a tool reads from a file can be saved as one.
        let fileName: String? = {
            if field.key == "value.json" {
                guard let key = full.jsonKey else { return "key.json" }
                if key.project.isEmpty { return "key.json" }
                if key.keyId.isEmpty { return "\(key.project).json" }
                return "\(key.project)-\(key.keyId.prefix(12)).json"
            }
            if field.key == "value.private_key" && full.item.kind == "certificate" { return "privkey.pem" }
            return nil
        }()

        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 0) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(field.label).font(.kcLabel).foregroundStyle(Palette.mute)
                    if !shown {
                        HStack(spacing: 8) {
                            DetailDots(count: 8)
                            if !field.display.isEmpty && field.display != field.value {
                                Text(field.display).font(.kcLabel).foregroundStyle(Palette.mute)
                            }
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                DetailRevealButton(shown: shown) { context.toggle(field.key) }
                if let fileName {
                    ItemIconButton(symbol: "arrow.down.to.line", label: L("itm_save_file")) {
                        context.saveFile(name: fileName, text: field.value)
                    }
                }
                DetailCopyButton(action: copy)
            }
            if shown {
                if seed {
                    seedWords
                } else {
                    Text(field.value)
                        .font(.geistMono(12)).lineSpacing(4)
                        .foregroundStyle(Palette.dim)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.top, 4).padding(.trailing, 12)
                }
            }
        }
        .padding(.leading, 16).padding(.trailing, 4).padding(.vertical, 10)
        .contentShape(Rectangle())
        .onTapGesture(perform: copy)
        .animation(.easeInOut(duration: 0.2), value: shown)
    }

    @ViewBuilder private var seedWords: some View {
        let words = field.value.split(whereSeparator: { $0.isWhitespace }).map(String.init)
        let unknown = full.seed?.unknownWord.map { Int($0) }
        ItemFlow(spacing: 6, lineSpacing: 6) {
            ForEach(Array(words.enumerated()), id: \.offset) { index, word in
                HStack(spacing: 0) {
                    Text("\(index + 1)").font(.geist(11)).foregroundStyle(Palette.mute).frame(width: 20, alignment: .leading)
                    Text(word).font(.geistMono(14)).foregroundStyle(Palette.text)
                }
                .padding(.horizontal, 8).padding(.vertical, 6)
                .frame(minWidth: 104, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Palette.field))
                .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).stroke(index == unknown ? Palette.warn : Palette.line, lineWidth: 1))
            }
        }
        .padding(.top, 6).padding(.trailing, 12)
        if let check = full.seed, check.state != "not_english", let message = check.message {
            let ok = check.state == "valid"
            HStack(spacing: 6) {
                Image(systemName: ok ? "checkmark" : "shield").font(.system(size: 13)).foregroundStyle(ok ? Palette.success : Palette.warn)
                Text(message).font(.kcCaption).foregroundStyle(ok ? Palette.success : Palette.warn)
            }
            .padding(.top, 8).padding(.trailing, 12)
        }
    }
}

private struct WifiQrRow: View {
    let field: Field
    @ObservedObject var context: DetailContext

    var body: some View {
        let shown = context.isRevealed(field.key)
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 0) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(field.label).font(.kcLabel).foregroundStyle(Palette.mute)
                    Text(L("itm_qr_hint")).font(.kcCaption).foregroundStyle(Palette.dim)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                QuietButton(L(shown ? "hide" : "itm_show_qr")) { context.toggle(field.key) }
            }
            if shown {
                ItemQrCode(text: field.value)
                    .frame(maxWidth: 260)
                    .frame(maxWidth: .infinity)
                    .padding(.top, 10).padding(.trailing, 12).padding(.bottom, 4)
            }
        }
        .padding(.leading, 16).padding(.trailing, 4).padding(.vertical, 10)
        .animation(.easeInOut(duration: 0.2), value: shown)
    }
}

// MARK: - Certificate

/// The certificate's state in chips: validity, whether its key fits, key type, self-signed.
struct DetailCertificateStatus: View {
    let info: CertificateInfo

    var body: some View {
        DetailRowShell(L("itm_status")) {
            ItemFlow(spacing: 6, lineSpacing: 6) {
                let validity: Color = info.validity == "valid" ? Palette.success : (info.validity == "expired" ? Palette.danger : Palette.warn)
                StatusChip(text: info.validityLabel, color: validity, symbol: info.validity == "valid" ? "checkmark" : "clock")
                if let label = info.keyCheckLabel {
                    let spec = keySpec(info.keyCheck)
                    StatusChip(text: label, color: spec.0, symbol: spec.1)
                }
                if !info.keyType.isEmpty { StatusChip(text: info.keyType, color: Palette.dim, symbol: "key") }
                if info.selfSigned { StatusChip(text: L("itm_self_signed"), color: Palette.dim, symbol: "shield") }
            }
        }
    }

    private func keySpec(_ check: String?) -> (Color, String) {
        switch check {
        case "matches": return (Palette.success, "checkmark")
        case "mismatch": return (Palette.danger, "exclamationmark.shield")
        case "needs_password": return (Palette.warn, "lock")
        default: return (Palette.mute, "key")
        }
    }
}

// MARK: - One-time code

/// The one-time code, refreshed every second, with its countdown.
struct DetailTotpRow: View {
    let id: String
    @ObservedObject var context: DetailContext
    @State private var code: TotpCode?
    @Environment(\.look) private var look

    var body: some View {
        // Never empty: an empty Group drops its modifiers, and the task would never run to fetch the first code.
        ZStack {
            if let now = code {
                let low = now.remaining <= 5
                let label = L("one_time_code")
                let copy: () -> Void = { context.copy(now.code, secret: true) }
                DetailRowShell(label, onTap: copy, buttons: {
                    DetailCopyButton(action: copy)
                }, content: {
                    HStack(spacing: 12) {
                        ZStack {
                            CountdownRing(period: now.period, low: low, size: 30)
                            Text("\(now.remaining)").font(.geist(10)).foregroundStyle(Palette.mute)
                        }
                        let half = now.code.count / 2
                        Text(String(now.code.prefix(half)) + " " + String(now.code.dropFirst(half)))
                            .font(.geistMono(28)).tracking(2)
                            .foregroundStyle(low ? Palette.warn : look.accentText)
                    }
                })
            } else {
                Color.clear.frame(height: 1)
            }
        }
        .task(id: id) {
            while !Task.isCancelled {
                // Asked of the vault once a period; the seconds left come from the clock.
                code = TotpCache.code(id)
                // On the second's edge, so the number and the smooth ring turn over together.
                let millis = Int(Date().timeIntervalSince1970 * 1000) % 1000
                try? await Task.sleep(nanoseconds: UInt64(1000 - millis) * 1_000_000)
            }
        }
    }
}

// MARK: - Backup codes, history, apps

/// 2FA backup codes: hidden; open, each can be copied and ticked off once used.
struct DetailBackupCodesRow: View {
    let id: String
    let codes: [BackupCodeInfo]
    @ObservedObject var context: DetailContext
    let onChanged: () -> Void
    @Environment(\.look) private var look
    @EnvironmentObject private var session: Session

    var body: some View {
        let shown = context.isRevealed("backup_codes")
        let label = L("itm_backup_codes")
        let used = codes.filter { $0.usedAt != nil }.count
        let count = Lp("itm_codes", codes.count)
        let summary: String = used == 0 ? count : (used == codes.count ? L("itm_codes_all_used", count) : L("itm_codes_unused", count, codes.count - used))
        let all = codes.map { $0.code }.joined(separator: "\n")

        VStack(alignment: .leading, spacing: 0) {
            DetailRowShell(label, onTap: { context.toggle("backup_codes") }, buttons: {
                DetailRevealButton(shown: shown) { context.toggle("backup_codes") }
                DetailCopyButton { context.copy(all, secret: true) }
            }, content: {
                HStack(spacing: 8) {
                    if !shown { DetailDots(count: 8) }
                    Text(summary).font(.kcLabel).foregroundStyle(Palette.mute)
                }
            })
            if shown {
                ForEach(codes, id: \.index) { code in
                    let isUsed = code.usedAt != nil
                    HStack(spacing: 0) {
                        ItemIconButton(
                            symbol: isUsed ? "checkmark.square" : "square",
                            color: isUsed ? Palette.success : Palette.dim,
                            label: L("itm_mark_used")
                        ) { mark(code, used: !isUsed) }
                        VStack(alignment: .leading, spacing: 1) {
                            Text(code.code).font(.geistMono(15))
                                .strikethrough(isUsed)
                                .foregroundStyle(isUsed ? Palette.mute : Palette.text)
                            if let at = code.usedAt {
                                Text(L("itm_used_ago", relativeTime(at))).font(.kcLabel).foregroundStyle(Palette.mute)
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        DetailCopyButton { context.copy(code.code, secret: true) }
                    }
                    .padding(.horizontal, 4)
                    .frame(minHeight: 48)
                }
                Text(L("itm_codes_hint")).font(.kcLabel).foregroundStyle(Palette.mute)
                    .padding(.horizontal, 16).padding(.bottom, 12)
            }
        }
        .animation(.easeInOut(duration: 0.2), value: shown)
    }

    private func mark(_ code: BackupCodeInfo, used: Bool) {
        do {
            _ = try KeycoveCore.setBackupCodeUsed(id: id, index: code.index, used: used)
            session.reload()
            onChanged()
        } catch {
            Toaster.shared.show(describe(error))
        }
    }
}

/// Earlier passwords, newest first, each hidden until shown.
struct DetailHistoryRow: View {
    let history: [PastPasswordInfo]
    @ObservedObject var context: DetailContext
    @State private var open = false

    var body: some View {
        let label = L("itm_password_history")
        VStack(alignment: .leading, spacing: 0) {
            DetailRowShell(label, onTap: { open.toggle() }, buttons: {
                Image(systemName: open ? "chevron.up" : "chevron.down")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(Palette.dim)
                    .frame(width: 44, height: 44)
            }, content: {
                Text("\(history.count)").font(.kcCallout).foregroundStyle(Palette.dim)
            })
            if open {
                ForEach(Array(history.enumerated()), id: \.offset) { index, past in
                    let key = "history.\(index)"
                    let shown = context.isRevealed(key)
                    HStack(spacing: 0) {
                        VStack(alignment: .leading, spacing: 2) {
                            if shown {
                                Text(past.password).font(.geistMono(14)).foregroundStyle(Palette.text).textSelection(.enabled)
                            } else {
                                DetailDots(count: past.password.count)
                            }
                            Text(L("itm_replaced", relativeTime(past.replacedAt))).font(.kcLabel).foregroundStyle(Palette.mute)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        DetailRevealButton(shown: shown) { context.toggle(key) }
                        DetailCopyButton { context.copy(past.password, secret: true) }
                    }
                    .padding(.leading, 16).padding(.trailing, 4)
                    .frame(minHeight: 52)
                }
                Spacer().frame(height: 6)
            }
        }
        .animation(.easeInOut(duration: 0.2), value: open)
    }
}

/// A login's app links, as the desktop lists them.
struct DetailAppsRow: View {
    let apps: [AppLinkInput]
    private let labels: [String: String] = Dictionary(
        KeycoveCore.platforms().map { ($0.key, $0.label) }, uniquingKeysWith: { first, _ in first }
    )

    var body: some View {
        DetailRowShell(L("itm_apps")) {
            VStack(alignment: .leading, spacing: 8) {
                ForEach(Array(apps.enumerated()), id: \.offset) { _, link in
                    let name = !link.name.isEmpty ? link.name : (!link.id.isEmpty ? link.id : link.title)
                    let parts: [String] = [
                        labels[link.platform] ?? link.platform,
                        (!link.id.isEmpty && link.id != name) ? link.id : nil,
                        link.title.isEmpty ? nil : L("itm_title_contains", link.title),
                    ].compactMap { $0 }
                    VStack(alignment: .leading, spacing: 1) {
                        Text(name).font(.kcBody).foregroundStyle(Palette.text)
                        Text(parts.joined(separator: " · ")).font(.kcLabel).foregroundStyle(Palette.mute)
                    }
                }
            }
        }
    }
}
