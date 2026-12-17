import SwiftUI
import KeycoveCore

/// What was moved to the trash: restore it, delete it for good, or empty the trash. (Android's `TrashScreen`.)
struct TrashScreen: View {
    @EnvironmentObject private var session: Session
    @State private var items: [Item] = []
    @State private var loaded = false
    @State private var pendingDelete: Item?
    @State private var confirmEmpty = false
    @Environment(\.look) private var look

    var body: some View {
        List {
            if items.isEmpty {
                if loaded { emptyState }
            } else {
                Text(L("home_trash_hint"))
                    .font(.kcCaption)
                    .foregroundStyle(Palette.mute)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 12).padding(.bottom, 6)
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                    .listRowInsets(EdgeInsets(top: 4, leading: 8, bottom: 4, trailing: 8))
                ForEach(items, id: \.id) { item in
                    row(item)
                }
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .readableWidth()
        .keycoveScreen()
        .navigationTitle(L("home_trash"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if !items.isEmpty {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(L("home_empty_trash"), role: .destructive) { confirmEmpty = true }
                        .foregroundStyle(Palette.danger)
                }
            }
        }
        .onAppear(perform: load)
        .onReceive(session.$all) { _ in load() }
        .alert(
            L("home_delete_forever_q"),
            isPresented: Binding(get: { pendingDelete != nil }, set: { if !$0 { pendingDelete = nil } }),
            presenting: pendingDelete
        ) { item in
            Button(L("home_delete_forever"), role: .destructive) { deleteForever(item) }
            Button(L("cancel"), role: .cancel) {}
        } message: { item in
            Text(L("home_delete_forever_text", item.title.isEmpty ? L("untitled") : item.title))
        }
        .alert(L("home_empty_trash_q"), isPresented: $confirmEmpty) {
            Button(L("home_empty_trash"), role: .destructive) { empty() }
            Button(L("cancel"), role: .cancel) {}
        } message: {
            Text(Lp("home_empty_trash_text", items.count))
        }
    }

    private func row(_ item: Item) -> some View {
        HomeItemRow(
            item: item,
            subtitle: L("home_trashed_ago", relativeTime(item.updatedAt)),
            onOpen: {}
        ) {
            HStack(spacing: 0) {
                Button {
                    restore(item)
                } label: {
                    Image(systemName: "arrow.uturn.backward")
                        .font(.system(size: 16)).foregroundStyle(look.accentText)
                        .frame(width: 40, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(L("home_restore"))
                Button {
                    pendingDelete = item
                } label: {
                    Image(systemName: "trash")
                        .font(.system(size: 16)).foregroundStyle(Palette.danger)
                        .frame(width: 40, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(L("home_delete_forever"))
            }
        }
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .listRowInsets(EdgeInsets(top: 1, leading: 8, bottom: 1, trailing: 8))
        .swipeActions(edge: .leading, allowsFullSwipe: true) {
            Button { restore(item) } label: { Label(L("home_restore"), systemImage: "arrow.uturn.backward") }
                .tint(look.accent)
        }
        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
            Button(role: .destructive) { pendingDelete = item } label: { Label(L("home_delete_forever"), systemImage: "trash") }
        }
    }

    private var emptyState: some View {
        VStack(spacing: 0) {
            Image(systemName: "trash")
                .font(.system(size: 22))
                .foregroundStyle(look.accentText)
                .frame(width: 56, height: 56)
                .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(look.accent.opacity(0.16)))
            Text(L("home_trash_empty")).font(.kcHeadline).foregroundStyle(Palette.text).padding(.top, 14)
            Text(L("home_trash_empty_text")).font(.kcCallout).foregroundStyle(Palette.mute).padding(.top, 4)
                .multilineTextAlignment(.center)
        }
        .frame(maxWidth: .infinity)
        .padding(.top, 72)
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
    }

    private func load() {
        let trashed = (try? KeycoveCore.trashedItems()) ?? []
        items = trashed.sorted { $0.updatedAt > $1.updatedAt }
        loaded = true
    }

    private func restore(_ item: Item) {
        HomeActions.restore(id: item.id)
        Toaster.shared.show(L("home_restored"))
        load()
    }

    private func deleteForever(_ item: Item) {
        do {
            try KeycoveCore.deleteItem(id: item.id)
            Toaster.shared.show(L("home_deleted_forever"))
            session.reload(quiet: true)
            load()
        } catch {
            Toaster.shared.show(describe(error))
        }
    }

    private func empty() {
        do {
            let count = try KeycoveCore.emptyTrash()
            Toaster.shared.show(Lp("home_trash_emptied", Int(count)))
            session.reload(quiet: true)
            load()
        } catch {
            Toaster.shared.show(describe(error))
        }
    }
}
