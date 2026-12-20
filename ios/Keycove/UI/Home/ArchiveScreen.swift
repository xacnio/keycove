import SwiftUI
import KeycoveCore

/// What was archived: kept, but out of the lists, search, AutoFill and the audit. A row opens the item; its menu (or
/// choosing many) brings it back with Unarchive. (Android's `ArchiveScreen`, next to the trash.)
struct ArchiveScreen: View {
    @EnvironmentObject private var session: Session
    @StateObject private var memo = HomeListMemo()
    @StateObject private var choice = HomeChoice()
    @State private var undo: Item?
    @Environment(\.look) private var look

    var body: some View {
        // The library's archive, by title; asked again when the session's archive changes.
        let items = memo.output(HomeListMemo.Input(
            items: session.archived, category: HomeCategory.archive, filter: "", sort: HomeCategory.sortName, cardFilter: .all, layout: .grid
        )).shown
        List {
            if items.isEmpty {
                emptyState
            } else {
                Text(L("archive_banner"))
                    .font(.kcCaption)
                    .foregroundStyle(Palette.onBackdropText)
                    .onBackdrop()
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 12).padding(.bottom, 6)
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                    .listRowInsets(EdgeInsets(top: 4, leading: 8, bottom: 4, trailing: 8))
                ForEach(items, id: \.id) { item in
                    HomeListRow(item: item, onTrash: trash)
                }
            }
        }
        .listStyle(.plain)
        .hidesScrollBackground()
        .homeSelection()
        .environment(\.homeChoice, choice)
        .scrollThumb()
        .readableWidth()
        .keycoveScreen()
        .navigationTitle(L("archive"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .principal) {
                if choice.active {
                    HomeChoiceTitle(choice: choice)
                } else {
                    Text(L("archive")).font(.geist(17, .semibold)).foregroundStyle(Palette.text).lineLimit(1)
                }
            }
        }
        .homeChoosing(choice, shown: choice.active ? items.map(\.id) : [], archive: true)
        .homeUndoBar(item: $undo)
        // Nothing left to choose from: choosing ends.
        .onChangeCompat(of: items.isEmpty) { _, empty in if empty { choice.end() } }
    }

    private var emptyState: some View {
        VStack(spacing: 0) {
            Image(systemName: "archivebox")
                .font(.system(size: 22))
                .foregroundStyle(look.accentText)
                .frame(width: 56, height: 56)
                .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(look.accent.opacity(0.16)))
            Text(L("archive_empty")).font(.kcHeadline).foregroundStyle(Palette.text).padding(.top, 14)
            Text(L("archive_empty_text")).font(.kcCallout).foregroundStyle(Palette.dim).padding(.top, 4)
                .multilineTextAlignment(.center)
        }
        .padding(.horizontal, 20).padding(.vertical, 24)
        .frame(maxWidth: .infinity)
        // A pane of glass, so the words read on any backdrop.
        .glass(RoundedRectangle(cornerRadius: cardRadius, style: .continuous))
        .padding(.horizontal, 4)
        .padding(.top, 48)
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
    }

    private func trash(_ item: Item) {
        if HomeActions.trash(item) { undo = item }
    }
}
