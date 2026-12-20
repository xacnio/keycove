import SwiftUI
import KeycoveCore

// Renewal reminders: an item may ask to have its password (or key) changed every so many days. The editor sets it, the
// item's page says where it stands, the security check lists those due. (Android's `item/Renewal.kt`.)

/// "Renew in 12 days", "Renewal due", "Renewal 3 days overdue".
func renewalText(_ renewal: RenewalInfo) -> String {
    if renewal.daysLeft < 0 { return L("renewal_late", Int(-renewal.daysLeft)) }
    if renewal.daysLeft == 0 { return L("renewal_due") }
    return L("renewal_in", Int(renewal.daysLeft))
}

/// Red once due, amber within a week, quiet before.
func renewalColor(_ state: String) -> Color {
    switch state {
    case "due": return Palette.danger
    case "soon": return Palette.warn
    default: return Palette.dim
    }
}

/// Marks the item renewed now: its reminder starts over. True when it was.
@MainActor
func markItemRenewed(id: String) -> Bool {
    do {
        try KeycoveCore.markRenewed(id: id)
        Session.shared.reload()
        Toaster.shared.show(L("renewal_marked"))
        return true
    } catch {
        Toaster.shared.show(describe(error))
        return false
    }
}

/// The editor's reminder: off, or every so many days (the library's choices), as one field that opens a menu.
struct RenewalChoice: View {
    let days: UInt32?
    let onPick: (UInt32?) -> Void
    @Environment(\.look) private var look

    private static let choices = KeycoveCore.renewalChoices()

    private static func label(_ days: UInt32?) -> String {
        guard let days else { return L("renewal_off") }
        return L("renewal_every", Int(days))
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        VStack(alignment: .leading, spacing: 8) {
            SectionLabel(L("renewal")).padding(.top, 4)
            Menu {
                Button { onPick(nil) } label: {
                    if days == nil {
                        Label(Self.label(nil), systemImage: "checkmark")
                    } else {
                        Text(Self.label(nil))
                    }
                }
                ForEach(Self.choices, id: \.self) { choice in
                    Button { onPick(choice) } label: {
                        if days == choice {
                            Label(Self.label(choice), systemImage: "checkmark")
                        } else {
                            Text(Self.label(choice))
                        }
                    }
                }
            } label: {
                HStack(spacing: 10) {
                    Image(systemName: days == nil ? "clock" : "clock.arrow.circlepath")
                        .font(.system(size: 15)).foregroundStyle(days == nil ? Palette.mute : look.accentText).frame(width: 22)
                    Text(Self.label(days)).font(.kcBody).foregroundStyle(Palette.text)
                    Spacer(minLength: 0)
                    Image(systemName: "chevron.up.chevron.down").font(.system(size: 12, weight: .semibold)).foregroundStyle(Palette.mute)
                }
                .padding(.horizontal, 14).frame(minHeight: 48)
                .background(shape.fill(Palette.raised))
                .overlay(shape.stroke(Palette.line, lineWidth: 1))
                .contentShape(shape)
            }
            ItemHint(text: L("renewal_hint"))
        }
    }
}

/// The item page's reminder: when it is due, coloured as it nears, and Mark renewed.
struct RenewalRow: View {
    let id: String
    let renewal: RenewalInfo
    let onChanged: () -> Void

    var body: some View {
        let color = renewalColor(renewal.state)
        Panel {
            HStack(spacing: 12) {
                Image(systemName: renewal.state == "later" ? "clock.arrow.circlepath" : "clock.badge.exclamationmark")
                    .font(.system(size: 17))
                    .foregroundStyle(color)
                    .frame(width: 24)
                VStack(alignment: .leading, spacing: 2) {
                    Text(renewalText(renewal)).font(.kcBodyMedium).foregroundStyle(renewal.state == "later" ? Palette.text : color)
                    Text(L("renewal_every", Int(renewal.everyDays))).font(.kcCaption).foregroundStyle(Palette.mute)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                QuietButton(L("renewal_mark")) {
                    if markItemRenewed(id: id) { onChanged() }
                }
            }
            .padding(.horizontal, 14).padding(.vertical, 10)
        }
    }
}
