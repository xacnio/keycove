// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import SwiftUI
import KeycoveCore

/// Per list screen; rows find it in the environment (`homeChoice`).
@MainActor
final class HomeChoice: ObservableObject {
    @Published private(set) var active = false
    @Published private(set) var ids: Set<String> = []

    func start(with first: [String]) {
        active = true
        ids = Set(first)
    }

    func toggle(_ group: [String]) {
        if !group.isEmpty && group.allSatisfy(ids.contains) {
            ids.subtract(group)
        } else {
            ids.formUnion(group)
        }
    }

    func select(_ all: [String]) {
        ids = Set(all)
    }

    func end() {
        if active { active = false }
        if !ids.isEmpty { ids = [] }
    }
}

private struct HomeChoiceKey: EnvironmentKey {
    static var defaultValue: HomeChoice? { nil }
}

private struct HomeArrangeKey: EnvironmentKey {
    static var defaultValue: (() -> Void)? { nil }
}

extension EnvironmentValues {
    var homeChoice: HomeChoice? {
        get { self[HomeChoiceKey.self] }
        set { self[HomeChoiceKey.self] = newValue }
    }

    /// Set where the list can be reordered: starts the move mode with drag handles.
    var homeArrange: (() -> Void)? {
        get { self[HomeArrangeKey.self] }
        set { self[HomeArrangeKey.self] = newValue }
    }
}

/// Only this small view observes the choice, so rows don't redraw on every tap.
struct HomeChoiceCheck: View {
    @ObservedObject var choice: HomeChoice
    let ids: [String]
    var size: CGFloat = 22

    var body: some View {
        if choice.active {
            let count = ids.filter(choice.ids.contains).count
            HomeCheckMark(state: count == 0 ? .off : (count == ids.count ? .on : .part), size: size)
        }
    }
}

struct HomeCheckMark: View {
    enum Mark { case off, part, on }

    let state: Mark
    var size: CGFloat = 22
    @Environment(\.look) private var look

    var body: some View {
        let symbol: String
        switch state {
        case .off: symbol = "circle"
        case .part: symbol = "minus.circle.fill"
        case .on: symbol = "checkmark.circle.fill"
        }
        return Image(systemName: symbol)
            .font(.system(size: size))
            .foregroundStyle(state == .off ? Palette.mute : look.accentText)
            .frame(width: size + 18, height: 44)
            .accessibilityLabel(L("select"))
            .accessibilityAddTraits(state == .on ? .isSelected : [])
    }
}

// MARK: - The top bar

private struct HomeChoosing: ViewModifier {
    @ObservedObject var choice: HomeChoice
    /// Select all picks these; only chosen items still shown are acted on, as on every app.
    let shown: [String]
    let archive: Bool
    @EnvironmentObject private var session: Session
    @State private var pickingTag = false
    @State private var confirmTrash = false
    @State private var working = false

    func body(content: Content) -> some View {
        let chosen = choice.active ? self.chosen : []
        let everything = !shown.isEmpty && shown.allSatisfy(choice.ids.contains)
        content
            .navigationBarBackButtonHidden(choice.active)
            .toolbarItem(.topBarLeading, if: choice.active) {
                Button { choice.end() } label: { Image(systemName: "xmark") }
                    .accessibilityLabel(L("ios_close"))
            }
            .toolbarItemGroup(.topBarTrailing, if: choice.active) {
                Button(L(everything ? "deselect_all" : "select_all")) {
                    choice.select(everything ? [] : shown)
                }
                .disabled(shown.isEmpty)
                actions(chosen)
            }
            .alert(L("bulk_trash_confirm", chosen.count), isPresented: $confirmTrash) {
                Button(L("bulk_trash"), role: .destructive) { run("trash") }
                Button(L("cancel"), role: .cancel) {}
            }
            .sheet(isPresented: $pickingTag) {
                HomeTagNameSheet(
                    title: L("bulk_pick_tag"),
                    start: "",
                    button: L("tag_add"),
                    suggestions: HomeOverview.tags(session.all).map(\.path)
                ) { tag in
                    run("add_tag", tag: tag)
                }
            }
    }

    @MainActor private var chosen: [Item] {
        let visible = Set(shown)
        return (session.all + session.archived).filter { choice.ids.contains($0.id) && visible.contains($0.id) }
    }

    @MainActor @ViewBuilder
    private func actions(_ chosen: [Item]) -> some View {
        let none = chosen.isEmpty
        let starred = !none && chosen.allSatisfy(\.favorite)
        let tags = none ? [] : ((try? KeycoveCore.tagsOfItems(ids: chosen.map(\.id))) ?? [])
        Menu {
            Button { run(starred ? "unfavorite" : "favorite") } label: {
                Label(L(starred ? "bulk_unfavorite" : "bulk_favorite"), systemImage: starred ? "star.slash" : "star")
            }
            Button { pickingTag = true } label: {
                Label(L("tag_add"), systemImage: "tag")
            }
            Menu {
                ForEach(tags, id: \.self) { tag in
                    Button("#" + tag) { run("remove_tag", tag: tag) }
                }
            } label: {
                Label(L("tag_remove"), systemImage: "tag.slash")
            }
            .disabled(tags.isEmpty)
            if archive {
                Button { run("unarchive") } label: {
                    Label(L("unarchive_action"), systemImage: "tray.and.arrow.up")
                }
            } else {
                Button { run("archive") } label: {
                    Label(L("archive_action"), systemImage: "archivebox")
                }
            }
            Divider()
            Button(role: .destructive) { confirmTrash = true } label: {
                Label(L("bulk_trash"), systemImage: "trash")
            }
        } label: {
            Image(systemName: "ellipsis.circle")
        }
        .disabled(none || working)
        .accessibilityLabel(L("home_more"))
    }

    /// Off the main thread; items that already match aren't counted.
    @MainActor private func run(_ action: String, tag: String? = nil) {
        let ids = chosen.map(\.id)
        guard !ids.isEmpty, !working else { return }
        working = true
        Task { @MainActor in
            do {
                let changed = try await Task.detached(priority: .userInitiated) {
                    try KeycoveCore.bulkApply(ids: ids, action: action, tag: tag)
                }.value
                session.reload()
                Toaster.shared.show(L("bulk_done", Int(changed)))
                choice.end()
            } catch {
                Toaster.shared.show(describe(error))
            }
            working = false
        }
    }
}

extension View {
    func homeChoosing(_ choice: HomeChoice, shown: [String], archive: Bool = false) -> some View {
        modifier(HomeChoosing(choice: choice, shown: shown, archive: archive))
    }
}

struct HomeChoiceTitle: View {
    @ObservedObject var choice: HomeChoice

    var body: some View {
        Text(Lp("selection_count", choice.ids.count))
            .font(.geist(17, .semibold))
            .foregroundStyle(Palette.text)
            .lineLimit(1)
    }
}
