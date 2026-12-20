import SwiftUI
import KeycoveCore

// Choosing many items on a list for one action on them all: a row's menu › Select starts it, taps then choose, the top
// bar's menu stars, tags, archives or trashes the chosen ones. (Android's selection mode, the desktop's Ctrl+click.)

/// The items chosen on one list. Each list screen keeps its own; the rows find it in the environment (`homeChoice`).
@MainActor
final class HomeChoice: ObservableObject {
    /// Choosing: a row's tap chooses instead of opening.
    @Published private(set) var active = false
    @Published private(set) var ids: Set<String> = []

    /// Starts choosing with these (one item, or a site's logins) chosen.
    func start(with first: [String]) {
        active = true
        ids = Set(first)
    }

    /// An item in or out; a group (a site's logins) all in, or all out when every one of them was in.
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

extension EnvironmentValues {
    /// The list's choice of items, for its rows; nil where a list can't choose (the trash).
    var homeChoice: HomeChoice? {
        get { self[HomeChoiceKey.self] }
        set { self[HomeChoiceKey.self] = newValue }
    }
}

/// The round check at a row's end while choosing; nothing otherwise. Only this small view watches the choice, so the rows
/// themselves aren't drawn again on every tap.
struct HomeChoiceCheck: View {
    @ObservedObject var choice: HomeChoice
    /// The row's items: one, or a site's logins (checked when all are chosen, a dash when only some are).
    let ids: [String]
    var size: CGFloat = 22

    var body: some View {
        if choice.active {
            let count = ids.filter(choice.ids.contains).count
            HomeCheckMark(state: count == 0 ? .off : (count == ids.count ? .on : .part), size: size)
        }
    }
}

/// A round check: empty, ticked, or a dash for a group only partly chosen.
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

/// While choosing, the top bar is the choice's: Close where Back was, "N selected" as the title (the screens put
/// `HomeChoiceTitle` there), Select all (Deselect all once every shown item is in) and a menu of what can be done to the
/// chosen items at the other end: star (or unstar), add a tag, remove one of theirs, archive (or, in the archive,
/// unarchive) and move to the trash. The floating bar at the bottom stays away meanwhile (the screens hide it).
private struct HomeChoosing: ViewModifier {
    @ObservedObject var choice: HomeChoice
    /// The items the list shows: what Select all chooses, and the only chosen ones acted on (one a search or a change hid
    /// since stays as it is), as on every app.
    let shown: [String]
    /// In the Archive: Unarchive instead of Archive.
    let archive: Bool
    @EnvironmentObject private var session: Session
    @State private var pickingTag = false
    @State private var confirmTrash = false
    /// An action on the chosen items is under way (off the main thread): the menu waits for it.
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

    /// The chosen items the list still shows, as the vault has them now.
    @MainActor private var chosen: [Item] {
        let visible = Set(shown)
        return (session.all + session.archived).filter { choice.ids.contains($0.id) && visible.contains($0.id) }
    }

    /// The "…" menu: every action on the chosen items, the trash last (after asking).
    @MainActor @ViewBuilder
    private func actions(_ chosen: [Item]) -> some View {
        let none = chosen.isEmpty
        let starred = !none && chosen.allSatisfy(\.favorite)
        // The tags the chosen items have, each once (first spelling kept), A–Z, in the archive or the trash too: the
        // library's `tagsOfItems`.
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

    /// Does `action` (`favorite`, `unfavorite`, `add_tag`, `remove_tag`, `archive`, `unarchive`, `trash`) to the chosen
    /// items still shown (the library's `bulkApply`, off the main thread: it writes the vault), then says how many changed
    /// (one already so is not counted) and stops choosing.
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
    /// The top bar of a list while it is choosing (see `HomeChoosing`); `archive` for the Archive's Unarchive.
    func homeChoosing(_ choice: HomeChoice, shown: [String], archive: Bool = false) -> some View {
        modifier(HomeChoosing(choice: choice, shown: shown, archive: archive))
    }
}

/// "N selected", for a list's title while choosing.
struct HomeChoiceTitle: View {
    @ObservedObject var choice: HomeChoice

    var body: some View {
        Text(Lp("selection_count", choice.ids.count))
            .font(.geist(17, .semibold))
            .foregroundStyle(Palette.text)
            .lineLimit(1)
    }
}
