import SwiftUI
import KeycoveCore

// Tags as a tree under home's categories: `Work/Servers` sits under `Work`, a tag's list takes in the tags under it, and a
// tag can be renamed (the ones under it move along) or deleted. (Android's `home/Categories.kt`, the desktop's sidebar.)

/// Which tags with tags under them are folded, as the core keeps them for each profile (sealed with the vault key, next to
/// the vault: `foldedTags`). Open until folded, as on every app. Read once per profile and kept here while the vault is
/// open (`clear` when it locks).
enum HomeTagFold {
    /// What this iPhone kept before the core did: the folded tags in plain text (by lowercase path), for each profile. Moved
    /// into the core's list once, then deleted.
    private static var key: String { Shared.scoped("home_tags_folded") }
    /// What older builds kept: the open tags (closed until opened). It means nothing now and goes.
    private static let oldName = "home_tags_open"

    /// The profile and its folded tags, as last read or written.
    private static var cache: (profile: String, folded: [String])?

    /// The folded tags of the profile in use; empty while the vault is locked.
    static func read() -> [String] {
        let profile = Shared.profileId
        if let kept = cache, kept.profile == profile { return kept.folded }
        Shared.defaults.removeObject(forKey: Shared.scoped(oldName))
        if let old = Shared.defaults.stringArray(forKey: key) {
            if old.isEmpty || (try? KeycoveCore.importFoldedTags(folded: old)) != nil {
                Shared.defaults.removeObject(forKey: key)
            }
        }
        guard let folded = try? KeycoveCore.foldedTags() else { return [] }
        cache = (profile: profile, folded: folded)
        return folded
    }

    /// The list as the core just returned it (after a toggle, a rename or a delete).
    static func keep(_ folded: [String]) {
        cache = (profile: Shared.profileId, folded: folded)
    }

    /// Reads the core's list again on the next `read` (a tag was renamed or deleted: the core moved its folds along).
    static func reload() -> [String] {
        cache = nil
        return read()
    }

    /// The vault locked or another profile is in use: nothing of the list stays in memory.
    static func clear() {
        cache = nil
    }

    /// Forgets what a profile being removed had folded on this iPhone before the core kept it (never the one in use; the
    /// core's list goes with the profile's folder).
    static func forget(profile id: String) {
        Shared.defaults.removeObject(forKey: Shared.scoped("home_tags_folded", profile: id))
        Shared.defaults.removeObject(forKey: Shared.scoped(oldName, profile: id))
    }
}

/// A tag's icon (`TagNode.icon`, `tagIcon`: one of the library's `tagIconIds`) as an SF Symbol: the same set on every app
/// (Android's Material icons, the desktop's drawings). No icon, or an id a newer build knows: the tag glyph. (All of these
/// are in iOS 15's symbols.)
func tagIconSymbol(_ id: String?) -> String {
    switch id ?? "" {
    case "star": return "star"
    case "heart": return "heart"
    case "home": return "house"
    case "user": return "person"
    case "family": return "person.2"
    case "work": return "briefcase"
    case "school": return "graduationcap"
    case "bank": return "building.columns"
    case "wallet": return "wallet.pass"
    case "card": return "creditcard"
    case "cart": return "cart"
    case "gift": return "gift"
    case "game": return "gamecontroller"
    case "music": return "music.note"
    case "film": return "film"
    case "camera": return "camera"
    case "book": return "book"
    case "chat": return "bubble.left"
    case "mail": return "envelope"
    case "phone": return "iphone"
    case "globe": return "globe"
    case "cloud": return "cloud"
    case "server": return "server.rack"
    case "code": return "chevron.left.forwardslash.chevron.right"
    case "terminal": return "terminal"
    case "database": return "cylinder"
    case "key": return "key"
    case "shield": return "shield"
    case "lock": return "lock"
    case "wifi": return "wifi"
    case "home_iot": return "lightbulb"
    case "car": return "car"
    case "plane": return "airplane"
    case "health": return "cross.case"
    case "government": return "building.2"
    case "crypto": return "bitcoinsign.circle"
    case "folder": return "folder"
    case "archive": return "archivebox"
    default: return homeGlyph("Tag")
    }
}

/// The colours a tag's icon can be drawn in (`TagNode.color`, `tagColor`: an id of the library's `tagColors`), each with a
/// shade for the dark theme and one for the light, as on every app. No colour, or an id a newer build knows: the icon's usual
/// colour.
enum TagTint {
    /// Each colour's shades by its id, read once (they never change; the names are read where the picker shows them, in the
    /// language the library started with).
    private static let shades: [String: (dark: UInt32, light: UInt32)] = Dictionary(
        KeycoveCore.tagColors().map { ($0.id, (dark: $0.dark, light: $0.light)) },
        uniquingKeysWith: { first, _ in first }
    )

    /// The colour `id` stands for, in the shade of the theme in use (`ThemeFlag`, as `Palette`'s colours); nil: the icon's
    /// usual colour.
    static func color(_ id: String?) -> Color? {
        guard let id, !id.isEmpty, let shade = shades[id] else { return nil }
        return Color(rgb: ThemeFlag.light ? shade.light : shade.dark)
    }

    /// The colour of the tag at `path` (`tagColor`), as `color`.
    static func of(path: String) -> Color? {
        color(KeycoveCore.tagColor(path: path))
    }
}

/// A tag's icon changed (here, or another device's came with a sync): home's tags are read from the library again and
/// drawn with it. The views showing tags observe it.
@MainActor
final class HomeTagIcons: ObservableObject {
    static let shared = HomeTagIcons()
    @Published private(set) var revision = 0

    func changed() {
        HomeOverview.forget()
        revision += 1
    }
}

/// The tags as rows, indented by level, each with how many items it holds (those under it included). A tag with tags under
/// it opens and closes with its chevron; holding a tag offers Rename, Icon and Delete.
@MainActor
struct HomeTagTree: View {
    let nodes: [TagNode]
    /// The open category, to mark its tag.
    let selected: String?
    let onPick: (String) -> Void
    /// "New tag inside" a tag: the new-tag sheet, its name started with the tag's path and a slash.
    var onNew: ((String) -> Void)?
    @State private var folded: [String] = HomeTagFold.read()
    @State private var renaming: TagNode?
    @State private var deleting: TagNode?
    @State private var iconing: TagNode?

    /// The folded paths in lowercase, to look a row up in any case.
    private var foldedKeys: Set<String> { Set(folded.map { $0.lowercased() }) }

    /// The nodes to draw: those with no folded tag above them (the library's rule, `shownTags`).
    private var shown: [TagNode] {
        KeycoveCore.shownTags(nodes: nodes, folded: folded)
    }

    var body: some View {
        let keys = foldedKeys
        let foldRoom = shown.contains { $0.hasChildren }
        VStack(spacing: 6) {
            ForEach(shown, id: \.path) { node in
                HomeTagRow(
                    node: node,
                    open: !keys.contains(node.path.lowercased()),
                    foldRoom: foldRoom,
                    selected: HomeCategory.tag(node.path).caseInsensitiveCompare(selected ?? "") == .orderedSame,
                    onToggle: { toggle(node) },
                    onPick: { onPick(HomeCategory.tag(node.path)) }
                )
                .contextMenu {
                    if let onNew {
                        Button { onNew(node.path + "/") } label: { Label(L("tag_new_inside"), systemImage: "plus") }
                    }
                    Button { renaming = node } label: { Label(L("tag_rename"), systemImage: "pencil") }
                    Button { iconing = node } label: { Label(L("tag_icon"), systemImage: tagIconSymbol(node.icon)) }
                    Button(role: .destructive) { deleting = node } label: { Label(L("tag_delete"), systemImage: "trash") }
                }
            }
        }
        .sheet(isPresented: Binding(get: { renaming != nil }, set: { if !$0 { renaming = nil } })) {
            if let node = renaming {
                HomeTagNameSheet(
                    title: L("tag_rename"),
                    start: node.path,
                    note: L("tag_rename_text"),
                    button: L("tag_rename")
                ) { name in
                    rename(node, to: name)
                }
            }
        }
        .sheet(isPresented: Binding(get: { iconing != nil }, set: { if !$0 { iconing = nil } })) {
            if let node = iconing {
                HomeTagIconSheet(
                    tag: node.path,
                    current: node.icon,
                    currentColor: node.color,
                    onPick: { icon in setIcon(node, icon) },
                    onColor: { color in setColor(node, color) }
                )
            }
        }
        .alert(
            L("tag_delete"),
            isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
            presenting: deleting
        ) { node in
            Button(L("tag_delete"), role: .destructive) { delete(node) }
            Button(L("cancel"), role: .cancel) {}
        } message: { _ in
            Text(L("tag_delete_text"))
        }
    }

    private func toggle(_ node: TagNode) {
        guard let next = try? KeycoveCore.toggleFoldedTag(path: node.path) else { return }
        HomeTagFold.keep(next)
        folded = next
    }

    private func rename(_ node: TagNode, to name: String) {
        do {
            _ = try KeycoveCore.renameTag(from: node.path, to: name)
            // The core moved the folds along (the tag and those under it); the open category follows here.
            folded = HomeTagFold.reload()
            HomeTagMove.post(from: node.path, to: KeycoveCore.cleanTag(tag: name))
            // A tag no item has (made on its own) moves with no item changing: the tags are read again all the same.
            HomeTagIcons.shared.changed()
            Session.shared.reload()
            Toaster.shared.show(L("tag_renamed"))
        } catch {
            Toaster.shared.show(describe(error))
        }
    }

    /// Gives the tag `icon` (nil: the tag glyph again), kept in the vault and synced; only this tag's, not those under it.
    private func setIcon(_ node: TagNode, _ icon: String?) {
        do {
            try KeycoveCore.setTagIcon(path: node.path, icon: icon)
            HomeTagIcons.shared.changed()
            CloudSync.shared.soon()
        } catch {
            Toaster.shared.show(describe(error))
        }
    }

    /// Draws the tag's icon in `color` (an id of `tagColors`; nil: its usual colour), kept in the vault and synced; only this
    /// tag's, not those under it.
    private func setColor(_ node: TagNode, _ color: String?) {
        do {
            try KeycoveCore.setTagColor(path: node.path, color: color)
            HomeTagIcons.shared.changed()
            CloudSync.shared.soon()
        } catch {
            Toaster.shared.show(describe(error))
        }
    }

    private func delete(_ node: TagNode) {
        do {
            _ = try KeycoveCore.deleteTag(tag: node.path)
            // Its folds went with it (the core's); an open category on it shows All.
            folded = HomeTagFold.reload()
            HomeTagMove.post(from: node.path, to: "")
            HomeTagIcons.shared.changed()
            Session.shared.reload()
            Toaster.shared.show(L("tag_deleted"))
        } catch {
            Toaster.shared.show(describe(error))
        }
    }
}

/// A tag was renamed or deleted: an open list of it (a pushed category, an iPad's detail column) follows.
enum HomeTagMove {
    static let name = Notification.Name("dev.xacnio.keycove.tagMoved")

    /// `to` is the tag's new path, empty when it was deleted.
    static func post(from: String, to: String) {
        NotificationCenter.default.post(name: name, object: nil, userInfo: ["from": from, "to": to])
    }

    /// Where the open `category` goes after `note`, by the core's rule (`movedTagPath`): a tag category on the moved tag or
    /// under it moves along (deleted: All); any other stays.
    static func category(_ category: String, after note: Notification) -> String {
        guard let open = HomeCategory.tagOf(category),
              let from = note.userInfo?["from"] as? String,
              let to = note.userInfo?["to"] as? String else { return category }
        return KeycoveCore.movedTagPath(path: open, from: from, to: to).map(HomeCategory.tag) ?? HomeCategory.all
    }
}

/// One tag of the tree: a low row of glass, as home's category tiles, stepped in by its level. Its icon starts the row
/// (so the icons line up), the fold's chevron ends it.
private struct HomeTagRow: View {
    let node: TagNode
    let open: Bool
    /// Some tag in the tree has a fold: a row without one keeps its room at the end, so the counts line up.
    let foldRoom: Bool
    let selected: Bool
    let onToggle: () -> Void
    let onPick: () -> Void
    @Environment(\.look) private var look

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        HStack(spacing: 0) {
            Button(action: onPick) {
                HStack(spacing: 10) {
                    Image(systemName: tagIconSymbol(node.icon))
                        .font(.system(size: 17))
                        // Its own colour if it has one, chosen or not.
                        .foregroundStyle(TagTint.color(node.color) ?? (selected ? look.accentText : Palette.dim))
                        .frame(width: 22)
                    Text(node.name)
                        .font(.geist(15, .semibold))
                        .foregroundStyle(Palette.text)
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Text("\(node.count)")
                        .font(.geistMono(13))
                        .foregroundStyle(selected ? look.accentText : Palette.dim)
                        .fixedSize()
                }
                .padding(.leading, 14)
                .padding(.trailing, node.hasChildren ? 2 : (foldRoom ? 40 : 14))
                .frame(minHeight: 44)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(selected ? .isSelected : [])
            if node.hasChildren {
                Button(action: onToggle) {
                    Image(systemName: "chevron.right")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Palette.dim)
                        .rotationEffect(.degrees(open ? 90 : 0))
                        .frame(width: 38, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(node.name)
                .accessibilityAddTraits(open ? .isSelected : [])
            }
        }
        .glass(shape, tint: selected ? look.accent : nil)
        .overlay(shape.strokeBorder(selected ? look.accent.opacity(0.55) : Color.clear, lineWidth: 1))
        .contentShape(shape)
        // Each level a step in, as the desktop's sidebar draws it.
        .padding(.leading, CGFloat(min(node.depth, 6)) * 18)
    }
}

/// A tag's name typed (or picked from those in use): renaming a tag, or the tag to add to the chosen items. Takes paths
/// (`Work/Servers`).
@MainActor
struct HomeTagNameSheet: View {
    let title: String
    let start: String
    var note: String?
    let button: String
    /// Tags in use to pick from, narrowed by what is typed.
    var suggestions: [String] = []
    let onSave: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""

    private var clean: String { KeycoveCore.cleanTag(tag: name) }

    var body: some View {
        StackNavigation {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    if let note {
                        Text(note).font(.kcCallout).foregroundStyle(Palette.onBackdropText).onBackdrop()
                    }
                    KcField(label: L("tag_name"), text: $name, submitLabel: .done, onSubmit: save, autofocus: true)
                    ItemHint(text: L("tag_hint"))
                    PrimaryButton(title: button, enabled: !clean.isEmpty && clean != KeycoveCore.cleanTag(tag: start), action: save)
                    let typed = name.trimmingCharacters(in: .whitespaces)
                    let matching = suggestions.filter { typed.isEmpty || $0.localizedCaseInsensitiveContains(typed) }.prefix(30)
                    if !matching.isEmpty {
                        SectionLabel(L("tags_section")).padding(.top, 6)
                        ItemFlow {
                            ForEach(Array(matching), id: \.self) { tag in
                                ChoiceChip(text: "#" + tag, selected: tag.caseInsensitiveCompare(clean) == .orderedSame) {
                                    name = tag
                                }
                            }
                        }
                    }
                }
                .padding(20)
            }
            .dismissesKeyboardOnScroll()
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(L("ios_close")) { dismiss() }
                }
            }
            .keycoveScreen()
        }
        .sheetLook([.medium, .large], background: Palette.background)
        .preferredColorScheme(Palette.scheme)
        .onAppear { if name.isEmpty { name = start } }
    }

    private func save() {
        let tag = clean
        guard !tag.isEmpty, tag != KeycoveCore.cleanTag(tag: start) else { return }
        dismiss()
        onSave(tag)
    }
}

/// A tag's icon picked from the library's set (`tagIconIds`), as a grid: the one it has ringed in the accent (the tag glyph
/// when it has none). Default, or the tag glyph, takes it back to none. Above it the icon's colour (`tagColors`), kept as soon
/// as it is tapped and the sheet left open, so an icon can be picked in it next. Only this tag's: the tags under it keep
/// theirs.
@MainActor
struct HomeTagIconSheet: View {
    let tag: String
    /// The icon it has; nil: none (the tag glyph).
    let current: String?
    let onPick: (String?) -> Void
    /// A colour tapped (nil: Default, the icon's usual colour).
    let onColor: (String?) -> Void
    @Environment(\.dismiss) private var dismiss
    /// The colour it has, as tapped here; nil: none.
    @State private var color: String?

    init(
        tag: String,
        current: String?,
        currentColor: String?,
        onPick: @escaping (String?) -> Void,
        onColor: @escaping (String?) -> Void
    ) {
        self.tag = tag
        self.current = current
        self.onPick = onPick
        self.onColor = onColor
        _color = State(initialValue: currentColor)
    }

    /// The cell to ring: the tag glyph stands for none.
    private var chosen: String {
        guard let current, !current.isEmpty else { return HomeTagIconGrid.defaultId }
        return current
    }

    var body: some View {
        let chosen = self.chosen
        StackNavigation {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    Text("#" + tag)
                        .font(.kcCallout)
                        .foregroundStyle(Palette.onBackdropText)
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .onBackdrop()
                    HomeTagColorRow(chosen: color) { next in
                        guard next != color else { return }
                        color = next
                        onColor(next)
                    }
                    SectionLabel(L("tag_icon")).padding(.top, 4)
                    HomeTagIconGrid(chosen: chosen, tint: TagTint.color(color)) { choose($0) }
                    HStack {
                        Spacer()
                        QuietButton(L("tag_icon_default")) { choose(nil) }
                            .disabled(chosen == HomeTagIconGrid.defaultId)
                            .opacity(chosen == HomeTagIconGrid.defaultId ? 0.45 : 1)
                        Spacer()
                    }
                }
                .padding(20)
            }
            .navigationTitle(L("tag_icon_title"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(L("ios_close")) { dismiss() }
                }
            }
            .keycoveScreen()
        }
        .sheetLook([.medium, .large], background: Palette.background)
        .preferredColorScheme(Palette.scheme)
    }

    /// The tag glyph is no icon: it is kept as none, as Default does.
    private func choose(_ id: String?) {
        let next = id == HomeTagIconGrid.defaultId ? nil : id
        dismiss()
        if next != current { onPick(next) }
    }
}

/// The library's tag icons (`tagIconIds`) as a grid of cells, `chosen` ringed in the accent: the icon picker's and the new
/// tag sheet's.
@MainActor
struct HomeTagIconGrid: View {
    /// The cell to ring (`defaultId`, the tag glyph, for none).
    let chosen: String
    /// The colour chosen for the icon (`TagTint`), to see the icons in it; nil: their usual colours.
    var tint: Color? = nil
    let onChoose: (String) -> Void
    @Environment(\.look) private var look

    /// The set, in the order every app shows it (the tag glyph, the default, first).
    static let ids: [String] = KeycoveCore.tagIconIds()
    /// The tag glyph: no icon of its own.
    static let defaultId = "tag"

    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 56), spacing: 8)], spacing: 10) {
            ForEach(Self.ids, id: \.self) { id in
                cell(id, on: id == chosen)
            }
        }
    }

    private func cell(_ id: String, on: Bool) -> some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        return Button { onChoose(id) } label: {
            Image(systemName: tagIconSymbol(id))
                .font(.system(size: 20))
                .foregroundStyle(tint ?? (on ? look.accentText : Palette.text))
                .frame(width: 50, height: 50)
                .glass(shape, tint: on ? look.accent : nil)
                .padding(3)
                .overlay(
                    RoundedRectangle(cornerRadius: 15, style: .continuous)
                        .stroke(on ? look.accent : Color.clear, lineWidth: 2)
                )
                .frame(maxWidth: .infinity)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// The colours a tag's icon can take (`tagColors`, in the order every app shows them) as a row of round swatches after
/// Default (none: the icon's usual colour), each in the shade of the theme in use; the chosen one ringed, with a check. The
/// icon picker's and the new tag sheet's.
@MainActor
struct HomeTagColorRow: View {
    /// The colour chosen (an id of `tagColors`); nil or empty: Default.
    let chosen: String?
    let onChoose: (String?) -> Void

    /// The palette with its names in the library's language, read with the view.
    private let colors: [TagColor] = KeycoveCore.tagColors()

    var body: some View {
        let chosen = (self.chosen?.isEmpty ?? true) ? nil : self.chosen
        VStack(alignment: .leading, spacing: 8) {
            SectionLabel(L("tag_color"))
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 44), spacing: 4)], spacing: 6) {
                swatch(nil, label: L("tag_color_default"), on: chosen == nil)
                ForEach(colors, id: \.id) { color in
                    swatch(color, label: color.name, on: chosen == color.id)
                }
            }
        }
    }

    /// One colour as a circle (Default: an empty one, struck through), ringed with a check when it is the chosen one.
    private func swatch(_ color: TagColor?, label: String, on: Bool) -> some View {
        let fill = color.map { Color(rgb: ThemeFlag.light ? $0.light : $0.dark) }
        return Button { onChoose(color?.id) } label: {
            ZStack {
                if let fill {
                    Circle().fill(fill)
                } else {
                    Circle().strokeBorder(Palette.mute, lineWidth: 1.5)
                    if !on {
                        Rectangle()
                            .fill(Palette.mute)
                            .frame(width: 1.5, height: 30)
                            .rotationEffect(.degrees(45))
                    }
                }
                if on {
                    // Dark on the light shades of the dark theme, white on the deep ones of the light theme.
                    Image(systemName: "checkmark")
                        .font(.system(size: 13, weight: .bold))
                        .foregroundStyle(fill == nil ? Palette.text : (ThemeFlag.light ? Color.white : Color.black))
                }
            }
            .frame(width: 30, height: 30)
            .clipShape(Circle())
            .padding(3)
            .overlay(Circle().strokeBorder(on ? (fill ?? Palette.text) : Color.clear, lineWidth: 2))
            .frame(width: 44, height: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// The tags' heading with a + to make a new tag: there even before any tag is, so the first one can be made with no item.
struct HomeTagsHeader: View {
    let onNew: () -> Void
    @Environment(\.look) private var look

    var body: some View {
        HStack(alignment: .center, spacing: 8) {
            SectionLabel(L("tags_section"))
            Button(action: onNew) {
                Image(systemName: "plus")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(look.accentText)
                    .frame(width: 30, height: 30)
                    .glass(Circle())
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(L("tag_new"))
        }
    }
}

/// "New tag": a name (a path makes a tag under another, `Work/Servers`), an icon if wanted, Create. The tag stays with no
/// item until it is deleted (the core's `createTag`, synced). A name already in use stays on the sheet with a line under the
/// field; made, the sheet closes and `onMade` gets the tag's path.
@MainActor
struct HomeNewTagSheet: View {
    /// What the name starts as: empty, or a tag's path and a slash ("New tag inside").
    let start: String
    let onMade: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    @State private var icon = HomeTagIconGrid.defaultId
    /// The icon's colour (an id of `tagColors`); nil: its usual colour.
    @State private var color: String?
    /// The core said no to the name typed: it is a tag already (or the vault holds as many made tags as it keeps).
    @State private var exists = false

    private var clean: String { KeycoveCore.cleanTag(tag: name) }

    var body: some View {
        StackNavigation {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    KcField(
                        label: L("tag_name"),
                        text: $name,
                        error: exists && !clean.isEmpty ? L("tag_exists") : nil,
                        submitLabel: .done,
                        onSubmit: create,
                        autofocus: true
                    )
                    ItemHint(text: L("tag_new_hint"))
                    HomeTagColorRow(chosen: color) { color = $0 }.padding(.top, 6)
                    SectionLabel(L("tag_icon")).padding(.top, 6)
                    HomeTagIconGrid(chosen: icon, tint: TagTint.color(color)) { icon = $0 }
                    PrimaryButton(title: L("tag_create"), enabled: !clean.isEmpty && !exists, action: create)
                        .padding(.top, 6)
                }
                .padding(20)
            }
            .dismissesKeyboardOnScroll()
            .navigationTitle(L("tag_new"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(L("ios_close")) { dismiss() }
                }
            }
            .keycoveScreen()
        }
        .sheetLook([.large], background: Palette.background)
        .preferredColorScheme(Palette.scheme)
        .onAppear { if name.isEmpty { name = start } }
        // Another name typed: the line about the last one goes.
        .onChangeCompat(of: name) { _, _ in exists = false }
    }

    private func create() {
        let tag = clean
        guard !tag.isEmpty, !exists else { return }
        let made: Bool
        do {
            made = try KeycoveCore.createTag(path: tag)
        } catch {
            Toaster.shared.show(describe(error))
            return
        }
        guard made else {
            exists = true
            return
        }
        // The tag is made; an icon or a colour that fails to keep doesn't undo it.
        if icon != HomeTagIconGrid.defaultId {
            do {
                try KeycoveCore.setTagIcon(path: tag, icon: icon)
            } catch {
                Toaster.shared.show(describe(error))
            }
        }
        if let color {
            do {
                try KeycoveCore.setTagColor(path: tag, color: color)
            } catch {
                Toaster.shared.show(describe(error))
            }
        }
        onMade(tag)
        dismiss()
    }
}

/// A tag's list with nothing in it (a tag made on its own, or its last item moved on): a word to say so and Add item, which
/// asks for a new item carrying the tag or items already in the vault to give it (`HomeTagPickSheet`).
struct HomeEmptyTag: View {
    /// The tag's icon.
    let symbol: String
    /// The colour chosen for the tag's icon (`TagTint`); nil: the accent.
    var tint: Color? = nil
    let onAdd: () -> Void
    @Environment(\.look) private var look

    var body: some View {
        VStack(spacing: 0) {
            Image(systemName: symbol)
                .font(.system(size: 22))
                .foregroundStyle(tint ?? look.accentText)
                .frame(width: 56, height: 56)
                .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill((tint ?? look.accent).opacity(0.16)))
            Text(L("tag_empty"))
                .font(.kcHeadline).foregroundStyle(Palette.text).padding(.top, 14)
                .multilineTextAlignment(.center)
            Button(action: onAdd) {
                Label(L("tag_empty_add"), systemImage: "plus")
                    .font(.kcButton)
                    .foregroundStyle(.white)
                    .padding(.horizontal, 18)
                    .padding(.vertical, 10)
                    .background(Capsule().fill(look.accent))
                    .contentShape(Capsule())
            }
            .buttonStyle(.plain)
            .padding(.top, 16)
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
}

/// A tag's Add item › Choose existing: the vault's items (not those in the trash, the archive or a locked section) to give
/// the tag, searched and put together by site as the lists are. A group's check chooses all its logins (a dash when only
/// some are); its row opens it. Items that have the tag already stay checked and can't be chosen. Add to tag gives the tag
/// to the chosen ones (the library's `bulkApply`, synced as every change is) and closes.
@MainActor
struct HomeTagPickSheet: View {
    let tag: String
    @ObservedObject private var session = Session.shared
    @StateObject private var memo = HomeListMemo()
    @Environment(\.dismiss) private var dismiss
    @AppStorage(HomeSiteGrouping.key, store: Shared.defaults) private var groupSites = true
    @State private var query = ""
    /// What the list is filtered by: the query, a moment after the typing stops.
    @State private var filter = ""
    @State private var chosen: Set<String> = []
    /// The site groups turned from how they start: closed, or open while searching.
    @State private var turned: Set<String> = []
    @State private var working = false

    private var searching: Bool { !filter.trimmingCharacters(in: .whitespaces).isEmpty }

    var body: some View {
        let list = memo.output(HomeListMemo.Input(
            items: session.all, category: HomeCategory.all, filter: filter, sort: HomeCategory.sort, cardFilter: .all,
            layout: .sites, groupSites: groupSites
        ))
        // The items in the tag's list already: the tag itself, or one under it.
        let tagged = Set(list.shown.filter { !$0.tags.isEmpty && KeycoveCore.hasTag(tags: $0.tags, filter: tag) }.map(\.id))
        StackNavigation {
            List {
                if list.shown.isEmpty {
                    HomeEmptyList(vaultEmpty: session.all.isEmpty, searching: searching)
                } else {
                    ForEach(list.entries) { entry in
                        switch entry {
                        case .one(let item):
                            itemRow(item, tagged: tagged.contains(item.id))
                        case .site(let site, let name, let logins):
                            let open = turned.contains(site) != searching
                            siteRow(site: site, name: name, logins: logins, tagged: tagged, open: open)
                            if open {
                                ForEach(logins, id: \.id) { item in
                                    itemRow(item, tagged: tagged.contains(item.id), site: site)
                                }
                            }
                        }
                    }
                }
            }
            .listStyle(.plain)
            .hidesScrollBackground()
            .dismissesKeyboardOnScroll()
            .safeAreaInset(edge: .bottom) { footer }
            .navigationBarTitleDisplayMode(.inline)
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: L("search_hint"))
            // The list filters once typing pauses; an emptied field shows everything at once.
            .task(id: query) {
                if !query.trimmingCharacters(in: .whitespaces).isEmpty {
                    try? await Task.sleep(nanoseconds: 150_000_000)
                    if Task.isCancelled { return }
                }
                filter = query
            }
            // Each search starts with its groups open, the list with them closed.
            .onChangeCompat(of: filter) { _, _ in turned = [] }
            .toolbar {
                ToolbarItem(placement: .principal) {
                    VStack(spacing: 0) {
                        Text(L("tag_add_choose_existing")).font(.geist(16, .semibold)).foregroundStyle(Palette.text).lineLimit(1)
                        Text("#" + tag).font(.kcCaption).foregroundStyle(Palette.dim).lineLimit(1).truncationMode(.middle)
                    }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button(L("ios_close")) { dismiss() }
                }
            }
            .keycoveScreen()
        }
        .sheetLook([.large], background: Palette.background)
        .preferredColorScheme(Palette.scheme)
    }

    /// One item: its check at the end; one that has the tag already is checked, dimmed and can't be chosen.
    private func itemRow(_ item: Item, tagged: Bool, site: String? = nil) -> some View {
        let on = tagged || chosen.contains(item.id)
        return HomeItemRow(
            item: item,
            subtitle: tagged ? L("tag_pick_already") : site.flatMap { HomeSiteRows.line(item, site: $0) },
            onOpen: { toggle([item.id]) }
        ) {
            Button { toggle([item.id]) } label: {
                HomeCheckMark(state: on ? .on : .off)
            }
            .buttonStyle(.borderless)
        }
        .disabled(tagged)
        .opacity(tagged ? 0.6 : 1)
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .homeRowInsets(leading: site == nil ? 8 : 30)
    }

    /// A site with more than one login: a tap opens or closes it; its check chooses (or lets go of) every login of it that
    /// can be chosen.
    private func siteRow(site: String, name: String, logins: [Item], tagged: Set<String>, open: Bool) -> some View {
        let free = logins.map(\.id).filter { !tagged.contains($0) }
        let on = logins.filter { tagged.contains($0.id) || chosen.contains($0.id) }.count
        let mark: HomeCheckMark.Mark = on == 0 ? .off : (on == logins.count ? .on : .part)
        let count = Lp("site_group_accounts", logins.count)
        return HStack(spacing: 4) {
            Button {
                withAnimation(.easeOut(duration: 0.2)) {
                    if turned.contains(site) { turned.remove(site) } else { turned.insert(site) }
                }
            } label: {
                HStack(spacing: 14) {
                    HomeItemBadge(item: logins[0], size: 40).frame(width: 40)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(name).font(.geist(16, .semibold)).foregroundStyle(Palette.text).lineLimit(1)
                        Text(name == site ? count : "\(site) · \(count)")
                            .font(.kcCallout).foregroundStyle(Palette.dim).lineLimit(1)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    Image(systemName: "chevron.right")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(Palette.dim)
                        .rotationEffect(.degrees(open ? 90 : 0))
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 9)
                .contentShape(Rectangle())
            }
            .buttonStyle(HomeRowButtonStyle())
            .accessibilityHint(L("home_site_expand"))
            Button { toggle(free) } label: {
                HomeCheckMark(state: mark)
            }
            .buttonStyle(.borderless)
            .disabled(free.isEmpty)
        }
        .homeRowCard()
        .listRowBackground(Color.clear)
        .listRowSeparator(.hidden)
        .homeRowInsets()
    }

    /// Add to tag (N), over the bottom of the list.
    private var footer: some View {
        PrimaryButton(title: Lp("tag_pick_add", chosen.count), busy: working, enabled: !chosen.isEmpty, action: add)
            .padding(.horizontal, 16)
            .padding(.top, 10)
            .padding(.bottom, 12)
            .background(Palette.background.opacity(0.92).ignoresSafeArea(edges: .bottom))
    }

    /// An item in or out; a group all in, or all out when every one of it was in.
    private func toggle(_ ids: [String]) {
        guard !ids.isEmpty else { return }
        if ids.allSatisfy(chosen.contains) {
            chosen.subtract(ids)
        } else {
            chosen.formUnion(ids)
        }
    }

    /// Gives the tag to the chosen items still in the vault (off the main thread: it writes the vault), says to how many,
    /// and closes.
    private func add() {
        let ids = session.all.map(\.id).filter(chosen.contains)
        let tag = self.tag
        guard !ids.isEmpty, !working else { return }
        working = true
        Task {
            do {
                let changed = try await Task.detached(priority: .userInitiated) {
                    try KeycoveCore.bulkApply(ids: ids, action: "add_tag", tag: tag)
                }.value
                session.reload()
                Toaster.shared.show(Lp("tag_pick_added", Int(changed)))
                dismiss()
            } catch {
                Toaster.shared.show(describe(error))
                working = false
            }
        }
    }
}
