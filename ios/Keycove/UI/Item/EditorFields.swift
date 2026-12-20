import SwiftUI
import UIKit
import KeycoveCore

// The editor for every kind, driven by the kind's `EditorField`s as the desktop's form is (Android's `Editor.kt`).

private func keyboardFor(kind: String, key: String) -> UIKeyboardType {
    switch key {
    case "card.number", "card.expiry", "card.cvv", "card.pin", "value.port": return .numberPad
    case "url": return .URL
    case "identity.email", "value.email": return .emailAddress
    case "identity.phone": return .phonePad
    case "username": return kind == "login" ? .emailAddress : .default
    default: return .default
    }
}

private func capitalizationFor(_ key: String) -> TextInputAutocapitalization {
    switch key {
    case "title", "identity.full_name", "identity.city", "identity.country", "identity.address", "value.licensed_to", "value.network":
        return .words
    case "card.holder": return .characters
    case "notes": return .sentences
    default: return .never
    }
}

/// Groups a card number's digits as its network prints them, keeping the stored digits bare.
private func groupedCardNumber(_ digits: String) -> String {
    if digits.isEmpty || digits.contains(where: { !$0.isNumber }) { return digits }
    let formatted = KeycoveCore.cardInfo(number: digits, title: "").formatted
    return formatted.filter { $0.isNumber }.count == digits.count ? formatted : digits
}

/// Every field of the form, in the kind's on-screen order.
struct EditorFields: View {
    @ObservedObject var model: EditorModel
    let form: ItemInput
    let info: KindInfo
    let onGenerate: () -> Void
    let onLoadFile: (String) -> Void
    let onSheet: (EditorSheet) -> Void

    var body: some View {
        let protocolKey = form.read("value.protocol")
        let found: CardInfo? = info.usesCard ? KeycoveCore.cardInfo(number: form.card.number, title: form.title) : nil
        ForEach(info.fields.filter { $0.protocols.isEmpty || $0.protocols.contains(protocolKey) }, id: \.key) { field in
            FormRow(
                model: model, field: field, form: form, info: info, found: found, protocolKey: protocolKey,
                onGenerate: onGenerate, onLoadFile: onLoadFile, onSheet: onSheet
            )
            .id("\(form.kind).\(field.key)")
        }
    }
}

private struct FormRow: View {
    @ObservedObject var model: EditorModel
    let field: EditorField
    let form: ItemInput
    let info: KindInfo
    let found: CardInfo?
    let protocolKey: String
    let onGenerate: () -> Void
    let onLoadFile: (String) -> Void
    let onSheet: (EditorSheet) -> Void

    var body: some View {
        if field.key == "notes" {
            VStack(alignment: .leading, spacing: 12) {
                if form.kind == "server" { ConnectionPreview(form: form) }
                CustomFieldsEditor(
                    fields: Binding(get: { form.customFields }, set: { value in var next = form; next.customFields = value; model.set(next) }),
                    kinds: model.fieldKinds,
                    onAdd: { onSheet(.field) }
                )
                valueField(hint: nil)
                TagsEditor(
                    tags: Binding(get: { form.tags }, set: { value in var next = form; next.tags = value; model.set(next) }),
                    known: model.knownTags
                )
                // Every kind may ask to be renewed: a password, a key, a licence, a card's PIN.
                RenewalChoice(days: form.renewEveryDays) { days in
                    var next = form
                    next.renewEveryDays = days
                    model.set(next)
                    // The first reminder is when the system is asked for notifications (never at launch).
                    if days != nil { RenewalNotifications.shared.reminderSet() }
                }
            }
        } else if field.style == "choice" && field.options.count > 4 {
            // A long list (a server's protocol) is a menu, grouped, rather than a wall of chips.
            VStack(alignment: .leading, spacing: 8) {
                SectionLabel(field.label).padding(.top, 4)
                ChoiceMenu(field: field, selected: form.read(field.key)) { model.set(form.write(field.key, $0)) }
            }
        } else if field.style == "choice" {
            VStack(alignment: .leading, spacing: 8) {
                SectionLabel(field.label).padding(.top, 4)
                ItemFlow {
                    ForEach(field.options, id: \.key) { option in
                        ChoiceChip(text: option.label, selected: form.read(field.key) == option.key) {
                            model.set(form.write(field.key, option.key))
                        }
                    }
                }
            }
        } else if field.key == "url" {
            VStack(alignment: .leading, spacing: 12) {
                UrlsEditor(field: field, form: form) { model.set($0) }
                if info.usesUrlMatch { UrlMatchChoice(form: form) { model.set($0) } }
                if info.usesAutofill {
                    ItemSwitchRow(
                        label: L("itm_autofill"),
                        subtitle: L(form.autofill ? "itm_autofill_on_text" : "itm_autofill_off_text"),
                        isOn: Binding(get: { form.autofill }, set: { value in var next = form; next.autofill = value; model.set(next) })
                    )
                }
                if info.usesApps {
                    AppsEditor(
                        apps: Binding(get: { form.apps }, set: { value in var next = form; next.apps = value; model.set(next) }),
                        platforms: model.platforms,
                        onAdd: { onSheet(.app) }
                    )
                }
            }
        } else if field.key == "card.number", let found {
            VStack(alignment: .leading, spacing: 12) {
                CardPreview(form: form, found: found, kindOptions: model.cardKindOptions)
                    .padding(.bottom, 4)
                valueField(hint: nil, transform: cardNumberChanged)
                if let warning = found.warning { ItemHint(text: warning, color: Palette.warn) }
                CardTypeChoice(form: form, found: found, kindOptions: model.cardKindOptions) { model.set($0) }
            }
        } else if field.key == "title" {
            VStack(alignment: .leading, spacing: 6) {
                valueField(hint: nil)
                if info.usesCard, let auto = model.autoTitle, form.title == auto {
                    ItemHint(text: L("itm_title_from_card"))
                }
            }
        } else {
            let portHint = field.key == "value.port" ? KeycoveCore.defaultPort(protocol: protocolKey).map { String($0) } : nil
            VStack(alignment: .leading, spacing: 6) {
                valueField(hint: portHint)
                if field.key == "totp" {
                    TotpScanAction { model.set(form.write("totp", $0)) }
                }
                FieldExtras(model: model, field: field, form: form)
            }
        }
    }

    /// A title the number filled in follows the number until it is typed over.
    private func cardNumberChanged(_ next: ItemInput) -> ItemInput {
        let suggested = KeycoveCore.cardInfo(number: next.card.number, title: "").suggestedTitle
        let title = next.title
        let old = model.autoTitle
        guard title.isEmpty || title == old else { return next }
        model.autoTitle = suggested
        var result = next
        result.title = suggested ?? (title == old ? "" : title)
        return result
    }

    /// One text field of the form, with its filter, keyboard and buttons.
    private func valueField(hint: String?, transform: @escaping (ItemInput) -> ItemInput = { $0 }) -> some View {
        let value = form.read(field.key)
        let isCardNumber = field.input == "card_number"
        return VStack(alignment: .leading, spacing: 0) {
            EditField(
                label: field.label, value: value,
                hint: hint ?? (field.hint.isEmpty ? nil : field.hint),
                secret: field.hidden, mono: field.mono, multiline: field.multiline,
                keyboard: keyboardFor(kind: form.kind, key: field.key),
                capitalization: capitalizationFor(field.key),
                // Saving failed on this field: the core's words under it.
                error: model.problemKey == field.key ? model.error : nil,
                show: { isCardNumber ? groupedCardNumber($0) : $0 },
                accept: { typed, previous in accept(typed, previous) },
                actions: field.generate ? AnyView(
                    ItemIconButton(symbol: "wand.and.stars", color: Color.accentColor, label: L("generate"), action: onGenerate)
                ) : nil,
                onChange: { text in model.set(transform(form.write(field.key, text))) }
            )
            if field.loadsFile {
                ItemSmallAction(text: L("itm_load_file"), symbol: "folder", action: { onLoadFile(field.key) })
            }
            if field.key == "password", !value.isEmpty, !["wallet", "certificate", "ssh_key"].contains(form.kind) {
                StrengthBar(rating: KeycoveCore.passwordRating(password: value))
                    .padding(.top, 6).padding(.horizontal, 4)
            }
        }
    }

    /// What typing may do to a value of this field: keep it, change it, or be refused.
    private func accept(_ typed: String, _ previous: String) -> String? {
        switch field.input {
        case "":
            return field.key == "value.port" ? String(typed.filter { $0.isNumber }.prefix(5)) : typed
        case "card_number":
            let digits = typed.filter { $0.isNumber }
            return KeycoveCore.cardInputOk(field: field.input, text: digits) ? digits : nil
        case "card_expiry":
            guard KeycoveCore.cardInputOk(field: field.input, text: typed) else { return nil }
            return KeycoveCore.tidyCardExpiry(text: typed, growing: typed.count > previous.count) ?? typed
        default:
            return KeycoveCore.cardInputOk(field: field.input, text: typed) ? typed : nil
        }
    }
}

// MARK: - Extras under a field

/// What Keycove reads from a value while it is typed: key type, phrase check, certificate.
private struct FieldExtras: View {
    @ObservedObject var model: EditorModel
    let field: EditorField
    let form: ItemInput
    @EnvironmentObject private var session: Session

    var body: some View {
        let value = form.read(field.key)
        if form.kind == "ssh_key" && field.key == "value.private_key" {
            if value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                if model.working {
                    ItemHint(text: L("itm_working"))
                } else {
                    VStack(alignment: .leading, spacing: 4) {
                        ItemFlow(spacing: 4, lineSpacing: 0) {
                            ItemSmallAction(text: L("itm_ssh_ed25519"), symbol: "key") {
                                Task { await model.generateSshKey(kind: "ed25519", session: session) }
                            }
                            ItemSmallAction(text: L("itm_ssh_pq"), symbol: "atom") {
                                Task { await model.generateSshKey(kind: "post_quantum", session: session) }
                            }
                        }
                        ItemHint(text: L("itm_ssh_pq_text"))
                    }
                }
            } else {
                SshKeyHint(privateKey: value, passphrase: form.password)
            }
        } else if form.kind == "wallet" && field.key == "value.seed" && !value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            let check = KeycoveCore.checkRecoveryPhrase(phrase: value)
            if check.state != "not_english", let message = check.message {
                ItemHint(text: message, color: check.state == "valid" ? Palette.success : Palette.warn)
            }
        } else if form.kind == "api_key" && field.key == "value.json" && !value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            JsonKeyHint(text: value)
        } else if form.kind == "certificate" && field.key == "value.certificate" && !value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            CertificateHint(
                certificate: value, chain: form.read("value.chain"),
                privateKey: form.read("value.private_key"), password: form.password
            )
        }
    }
}

private struct SshKeyHint: View {
    let privateKey: String
    let passphrase: String
    @EnvironmentObject private var session: Session
    @State private var info: SshKeyInfo?

    private struct Query: Equatable {
        var key: String
        var passphrase: String
    }

    var body: some View {
        // Never empty: an empty Group drops its modifiers, and the task below would never run.
        ZStack(alignment: .leading) {
            if let key = info {
                if key.unreadable {
                    ItemHint(text: L("itm_ssh_unreadable"), color: Palette.warn)
                } else if key.fingerprint.isEmpty && key.encrypted {
                    ItemHint(text: L("itm_ssh_encrypted"), color: Palette.warn)
                } else {
                    ItemHint(text: [key.keyType, key.fingerprint].filter { !$0.isEmpty }.joined(separator: " · "), color: Palette.dim)
                }
            } else {
                Color.clear.frame(height: 0)
            }
        }
        .task(id: Query(key: privateKey, passphrase: passphrase)) {
            try? await Task.sleep(nanoseconds: 300_000_000)
            if Task.isCancelled { return }
            let key = privateKey, phrase = passphrase
            info = try? await session.work { try KeycoveCore.inspectSshKey(privateKey: key, passphrase: phrase) }
        }
    }
}

private struct JsonKeyHint: View {
    let text: String

    var body: some View {
        let result = read()
        if let line = result.line {
            ItemHint(text: line, color: result.failed ? Palette.warn : Palette.dim)
        }
    }

    private func read() -> (line: String?, failed: Bool) {
        do {
            guard let key = try KeycoveCore.readJsonKey(text: text) else { return (nil, false) }
            return ([key.kind, key.project, key.account].filter { !$0.isEmpty }.joined(separator: " · "), false)
        } catch {
            return (describe(error), true)
        }
    }
}

private struct CertificateHint: View {
    let certificate: String
    let chain: String
    let privateKey: String
    let password: String
    @EnvironmentObject private var session: Session
    @State private var info: CertificateInfo?

    private struct Query: Equatable {
        var certificate: String
        var chain: String
        var privateKey: String
        var password: String
    }

    var body: some View {
        // Never empty: an empty Group drops its modifiers, and the task below would never run.
        ZStack(alignment: .leading) {
            if let info {
                if let problem = info.error {
                    ItemHint(text: problem, color: Palette.warn)
                } else {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(info.subject).font(.kcCallout).foregroundStyle(Palette.text)
                        Text(info.validityLabel).font(.kcCaption)
                            .foregroundStyle(info.validity == "valid" ? Palette.success : (info.validity == "expired" ? Palette.danger : Palette.warn))
                        if let label = info.keyCheckLabel {
                            Text(label).font(.kcCaption).foregroundStyle(keyColor(info.keyCheck))
                        }
                        if !info.names.isEmpty {
                            Text(info.names.joined(separator: ", ")).font(.kcCaption).foregroundStyle(Palette.dim)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 4)
                }
            } else {
                Color.clear.frame(height: 0)
            }
        }
        .task(id: Query(certificate: certificate, chain: chain, privateKey: privateKey, password: password)) {
            try? await Task.sleep(nanoseconds: 300_000_000)
            if Task.isCancelled { return }
            let (c, ch, key, pw) = (certificate, chain, privateKey, password)
            info = try? await session.work {
                KeycoveCore.certificateInfo(certificate: c, chain: ch, privateKey: key, password: pw)
            }
        }
    }

    private func keyColor(_ check: String?) -> Color {
        switch check {
        case "matches": return Palette.success
        case "mismatch": return Palette.danger
        case "needs_password": return Palette.warn
        default: return Palette.mute
        }
    }
}

/// The command that opens the server, as it will be saved.
private struct ConnectionPreview: View {
    let form: ItemInput

    var body: some View {
        let port = Int(form.read("value.port")).flatMap { (1...65535).contains($0) ? UInt16($0) : nil }
        let command = KeycoveCore.connectionCommand(
            protocol: form.read("value.protocol"), host: form.read("value.host"), port: port,
            username: form.username, database: form.read("value.database")
        )
        if let command, !command.trimmingCharacters(in: .whitespaces).isEmpty {
            VStack(alignment: .leading, spacing: 2) {
                Text(L("itm_connection")).font(.kcLabel).foregroundStyle(Palette.mute)
                Text(command).font(.geistMono(14)).foregroundStyle(Palette.dim)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 4)
        }
    }
}

// MARK: - Logins

/// A login's addresses, one field each.
private struct UrlsEditor: View {
    let field: EditorField
    let form: ItemInput
    let onForm: (ItemInput) -> Void

    var body: some View {
        let urls = form.urls.isEmpty ? [""] : form.urls
        VStack(alignment: .leading, spacing: 8) {
            ForEach(Array(urls.enumerated()), id: \.offset) { index, url in
                EditField(
                    label: field.label, value: url, hint: field.hint.isEmpty ? nil : field.hint, keyboard: .URL,
                    accept: { typed, _ in typed.trimmingCharacters(in: .whitespaces) },
                    actions: (urls.count > 1 || !url.isEmpty) ? AnyView(
                        ItemIconButton(symbol: "xmark", label: L("itm_remove")) {
                            var next = urls
                            if next.indices.contains(index) { next.remove(at: index) }
                            onForm(withUrls(next))
                        }
                    ) : nil,
                    onChange: { typed in
                        var next = urls
                        if next.indices.contains(index) { next[index] = typed }
                        onForm(withUrls(next))
                    }
                )
            }
            if let last = urls.last, !last.trimmingCharacters(in: .whitespaces).isEmpty {
                ItemSmallAction(text: L("itm_add_website"), symbol: "plus") {
                    onForm(withUrls(urls + [""]))
                }
            }
        }
    }

    private func withUrls(_ urls: [String]) -> ItemInput {
        var next = form
        next.urls = urls
        return next
    }
}

/// Browser matching for a login: whole domain, this host, or pages under the exact address.
private struct UrlMatchChoice: View {
    let form: ItemInput
    let onForm: (ItemInput) -> Void

    var body: some View {
        let first = form.urls.first { !$0.trimmingCharacters(in: .whitespaces).isEmpty } ?? ""
        let domain = first.isEmpty ? "" : KeycoveCore.siteDomain(url: first)
        let host = KeycoveCore.hostOf(url: first)
        VStack(alignment: .leading, spacing: 8) {
            SectionLabel(L("itm_browser_matching")).padding(.top, 4)
            ItemFlow {
                ForEach([("domain", "itm_match_domain"), ("host", "itm_match_host"), ("url", "itm_match_url")], id: \.0) { key, label in
                    ChoiceChip(text: L(label), selected: form.urlMatch == key) {
                        var next = form
                        next.urlMatch = key
                        onForm(next)
                    }
                }
            }
            switch form.urlMatch {
            case "host":
                ItemHint(text: host.isEmpty ? L("itm_match_host_any") : L("itm_match_host_text", host))
            case "url":
                ItemHint(text: L("itm_match_url_text"))
            default:
                ItemHint(text: domain.isEmpty ? L("itm_match_domain_any") : L("itm_match_domain_text", domain))
            }
        }
    }
}

// MARK: - Cards

/// The card's picture, drawn live from what is typed.
private struct CardPreview: View {
    let form: ItemInput
    let found: CardInfo
    let kindOptions: [CardKindOption]

    /// The small line under the issuer: product, kind, business, virtual.
    private var productLine: String {
        let kind = form.card.kind ?? found.kind
        let virtual = form.card.virtualCard ?? found.virtualCard
        let kindLabel: String? = kindOptions.first { $0.key == kind }?.label ?? found.kindLabel
        var parts: [String] = [found.product, kindLabel].compactMap { $0 }
        if found.business { parts.append(L("itm_business")) }
        if virtual { parts.append(L("itm_virtual")) }
        return parts.joined(separator: " · ")
    }

    var body: some View {
        let look = CardLook(colors: found.colors, issuer: found.issuer, productLine: productLine, network: found.networkKey ?? found.network)
        CardFront(look: look, digits: form.card.number, formatted: found.formatted, holder: form.card.holder, expiry: form.card.expiry, reveal: true)
            .frame(maxWidth: 420)
            .frame(maxWidth: .infinity)
    }
}

/// The card's kind and the virtual switch: read from the number, open to correction.
private struct CardTypeChoice: View {
    let form: ItemInput
    let found: CardInfo
    let kindOptions: [CardKindOption]
    let onForm: (ItemInput) -> Void

    var body: some View {
        let kind = form.card.kind ?? found.kind
        let virtual = form.card.virtualCard ?? found.virtualCard
        VStack(alignment: .leading, spacing: 8) {
            SectionLabel(L("itm_card_type")).padding(.top, 4)
            ItemFlow {
                ForEach(kindOptions, id: \.key) { option in
                    ChoiceChip(text: option.label, selected: kind == option.key) {
                        // Kept only where it differs from what the number says.
                        var next = form
                        next.card.kind = option.key == found.kind ? nil : option.key
                        onForm(next)
                    }
                }
            }
            ItemSwitchRow(
                label: L("itm_virtual_card"),
                isOn: Binding(
                    get: { virtual },
                    set: { on in
                        var next = form
                        next.card.virtualCard = on == found.virtualCard ? nil : on
                        onForm(next)
                    }
                )
            )
            if form.card.kind == nil && form.card.virtualCard == nil && (found.kind != nil || found.virtualCard) {
                ItemHint(text: L("itm_card_detected"))
            }
        }
    }
}

/// A choice with many options as one field that opens a menu, its options in groups with an icon each (a server's
/// protocol: command line, file transfer, remote desktop, databases), as the desktop's editor shows it.
struct ChoiceMenu: View {
    let field: EditorField
    let selected: String
    let onPick: (String) -> Void
    @Environment(\.look) private var look

    private static let groups = ["cli", "files", "desktop", "database", "other"]

    static func group(_ key: String, _ option: String) -> String {
        guard key == "protocol" else { return "other" }
        switch option {
        case "ssh", "telnet": return "cli"
        case "sftp", "ftp", "ftps", "smb": return "files"
        case "rdp", "vnc": return "desktop"
        case "mysql", "postgresql", "mongodb", "redis", "mssql": return "database"
        default: return "other"
        }
    }

    static func symbol(_ group: String) -> String {
        switch group {
        case "cli": return "terminal"
        case "files": return "folder"
        case "desktop": return "display"
        case "database": return "cylinder.split.1x2"
        default: return "server.rack"
        }
    }

    var body: some View {
        let current = field.options.first { $0.key == selected }
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        Menu {
            ForEach(Self.groups, id: \.self) { group in
                let members = field.options.filter { Self.group(field.key, $0.key) == group }
                if !members.isEmpty {
                    Section(field.key == "protocol" ? L("choice_group_" + group) : "") {
                        ForEach(members, id: \.key) { option in
                            Button { onPick(option.key) } label: {
                                if option.key == selected {
                                    Label(option.label, systemImage: "checkmark")
                                } else {
                                    Label(option.label, systemImage: Self.symbol(group))
                                }
                            }
                        }
                    }
                }
            }
        } label: {
            HStack(spacing: 10) {
                Image(systemName: Self.symbol(Self.group(field.key, selected)))
                    .font(.system(size: 15)).foregroundStyle(look.accentText).frame(width: 22)
                Text(current?.label ?? "—").font(.kcBody).foregroundStyle(Palette.text)
                Spacer(minLength: 0)
                Image(systemName: "chevron.up.chevron.down").font(.system(size: 12, weight: .semibold)).foregroundStyle(Palette.mute)
            }
            .padding(.horizontal, 14).frame(minHeight: 48)
            .background(shape.fill(Palette.raised))
            .overlay(shape.stroke(Palette.line, lineWidth: 1))
            .contentShape(shape)
        }
    }
}
