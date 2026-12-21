// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import KeycoveCore

/// Links a standalone authenticator to its login, as on desktop: the code moves in and the authenticator
/// is trashed. Offered when a match exists. `onLinked` gets whether this item was trashed.
struct LinkPanel: View {
    let item: Item
    let onLinked: (Bool) -> Void

    @EnvironmentObject private var session: Session
    @Environment(\.look) private var look
    @State private var candidates: [LinkCandidate] = []
    @State private var open = false
    @State private var working = false

    private var linkable: Bool {
        !item.trashed && (item.kind == "authenticator" || (item.kind == "login" && !item.hasTotp))
    }

    var body: some View {
        Group {
            if linkable && !candidates.isEmpty {
                content
            }
        }
        .task(id: "\(item.id)|\(item.hasTotp)") { await load() }
    }

    @ViewBuilder private var content: some View {
        let fromLogin = item.kind == "login"
        let suggested = candidates.filter { $0.suggested }
        if fromLogin && suggested.isEmpty && !open {
            Button { open = true } label: {
                HStack(spacing: 8) {
                    Image(systemName: "link").font(.system(size: 15))
                    Text(L("lnk_link_authenticator")).font(.kcButton)
                }
                .foregroundStyle(Palette.dim)
                .frame(maxWidth: .infinity, minHeight: 48)
                .glass(RoundedRectangle(cornerRadius: 14, style: .continuous))
            }
            .buttonStyle(.plain)
        } else {
            let shown = open || suggested.isEmpty ? candidates : suggested
            let hidden = candidates.count - shown.count
            Panel {
                HStack(alignment: .top, spacing: 10) {
                    Image(systemName: "link").font(.system(size: 14)).foregroundStyle(Palette.mute).padding(.top, 2)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(L(fromLogin ? "lnk_link_authenticator" : "lnk_link_login"))
                            .font(.kcBody.weight(.semibold)).foregroundStyle(Palette.text)
                        Text(L(fromLogin ? "lnk_hint_login" : "lnk_hint_authenticator"))
                            .font(.kcCallout).foregroundStyle(Palette.mute)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.horizontal, 14).padding(.top, 12).padding(.bottom, 4)
                ForEach(shown, id: \.item.id) { candidate in
                    row(candidate, fromLogin: fromLogin)
                }
                if hidden > 0 {
                    Button { open = true } label: {
                        Text(L(fromLogin ? "lnk_all_authenticators" : "lnk_all_logins", hidden))
                            .font(.kcButton).foregroundStyle(Palette.dim)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, 14).padding(.vertical, 12)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                } else {
                    Spacer().frame(height: 4)
                }
            }
        }
    }

    private func row(_ candidate: LinkCandidate, fromLogin: Bool) -> some View {
        let other = candidate.item
        return Button { link(other, fromLogin: fromLogin) } label: {
            HStack(spacing: 12) {
                HomeItemBadge(item: other, size: 32)
                VStack(alignment: .leading, spacing: 1) {
                    Text(other.title.trimmingCharacters(in: .whitespaces).isEmpty ? L("untitled") : other.title)
                        .font(.kcBody.weight(.medium)).foregroundStyle(Palette.text).lineLimit(1)
                    if !other.subtitle.isEmpty {
                        Text(other.subtitle).font(.kcCallout).foregroundStyle(Palette.mute).lineLimit(1)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if candidate.suggested {
                    StatusChip(text: L("lnk_match"), color: look.accentText, symbol: "sparkles")
                }
                Text(L("lnk_link")).font(.kcButton).foregroundStyle(look.accentText)
            }
            .padding(.horizontal, 14).padding(.vertical, 9)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(working)
    }

    private func load() async {
        guard linkable else {
            candidates = []
            return
        }
        let target = item.id
        candidates = (try? await session.work { try KeycoveCore.linkCandidates(id: target) }) ?? []
    }

    private func link(_ other: Item, fromLogin: Bool) {
        let login = fromLogin ? item.id : other.id
        let authenticator = fromLogin ? other.id : item.id
        working = true
        Task {
            defer { working = false }
            do {
                let title = try await session.work {
                    try KeycoveCore.linkAuthenticator(login: login, authenticator: authenticator)
                }
                session.reload()
                Toaster.shared.show(L("lnk_linked", title))
                onLinked(!fromLogin)
            } catch {
                Toaster.shared.show(L("lnk_failed", describe(error)))
            }
        }
    }
}
