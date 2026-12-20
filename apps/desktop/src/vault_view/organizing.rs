//! Putting items in order beyond their kind (see `keycove_core::organize`): the tags as a tree in
//! the sidebar, the archive, renewal reminders, and choosing many items at once to act on them
//! together.

use super::item_pick::ItemPick;
use super::{Category, ListLine, VaultView, glyph_tag, item_badge, row};
use crate::tag_icons;
use crate::theme::{self, DANGER, DIM, MUTE, TEXT, WARN, accent_text, icon, icon_button, one_line, primary_button, px, rgb};
use gpui::prelude::*;
use gpui::{AnyElement, ClickEvent, Context, Entity, FontWeight, KeyDownEvent, Modifiers, MouseButton, SharedString, Subscription, Window, div};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_component::scroll::ScrollableElement;
use keycove_core::model::{Details, ItemKind, Overview};
use keycove_core::organize::{self, Bulk, Renewal, TagNode};
use keycove_core::ItemId;
use keycove_i18n::{t, tr};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

#[derive(Default)]
pub(super) struct State {
    /// The tag whose items the list shows (`Category::Tag`), as its whole path.
    pub(super) tag: Option<String>,
    /// The items chosen with Ctrl (Cmd) or Shift clicks, in the order chosen.
    pub(super) marked: Vec<ItemId>,
    /// Choosing was started from a row's "Select": the boxes show (even with one or no item
    /// chosen) and a plain click chooses, until Esc or leaving the list.
    pub(super) choosing: bool,
    /// Where a Shift click's range starts: the row clicked last.
    anchor: Option<ItemId>,
    /// The dialog open over the vault, if any.
    ask: Option<Ask>,
    /// The reminders of the items that have one, worked out again when the vault changes or an
    /// hour passes (it opens those items' secrets, for when their password last changed).
    renewals: RefCell<Option<(RenewalKey, Renewals)>>,
    /// The site groups opened in each list this session (by `VaultView::list_key`), by site.
    pub(super) open_sites: HashMap<String, HashSet<String>>,
    /// The site groups closed by hand during the search being typed (a search opens them all).
    pub(super) search_folded: HashSet<String>,
    /// The tag list's New menu is showing: a new item, or existing ones.
    pub(super) add_menu: bool,
}

/// What the vault looked like when the reminders were worked out: items, their revisions, the
/// locked ones, and the hour.
type RenewalKey = (usize, i64, usize, i64);

/// Each item's reminder, shared with the rows that show it.
type Renewals = Rc<HashMap<ItemId, Renewal>>;

const HOUR_MS: i64 = 60 * 60 * 1000;

/// A question the organizing actions ask first.
enum Ask {
    /// Making a tag with no items (`parent`: inside that one, prefilled): its name, the icon
    /// and colour picked for it (`None`: the tag glyph, the usual colour), and whether the name
    /// was already a tag.
    NewTag { input: Entity<InputState>, icon: Option<&'static str>, color: Option<&'static str>, exists: bool, _subscription: Subscription },
    RenameTag { path: String, input: Entity<InputState>, _subscription: Subscription },
    DeleteTag { path: String },
    /// Choosing the tag's icon and its colour.
    TagIcon { path: String },
    /// Adding a tag to `ids` (`add`: the chosen items, or the row right-clicked), or taking one
    /// off them.
    BulkTag { add: bool, ids: Vec<ItemId>, input: Entity<InputState>, _subscription: Subscription },
    /// Choosing existing items to put in the open tag.
    PickItems(Box<ItemPick>),
    BulkTrash,
    /// Deleting everything in the trash for good.
    EmptyTrash,
}

/// What a list row's right-click menu does.
#[derive(Clone, Copy)]
enum RowMenu {
    Select,
    /// Add a tag (`true`) or take one off.
    Tag(bool),
    Favorite,
    Archive(bool),
    Trash(bool),
}

impl VaultView {
    // Tags.

    /// The vault's tags as a tree, depth first, with their icons.
    pub(super) fn tag_nodes(&self) -> Vec<TagNode> {
        self.vault.as_ref().map(organize::vault_tag_tree).unwrap_or_default()
    }

    /// How each tag's icon is drawn (picture and colour), by tag path: for drawing several tags
    /// at once, and for the editor's chips.
    pub(super) fn tag_looks(&self) -> tag_icons::Looks {
        self.vault
            .as_ref()
            .map(|vault| tag_icons::Looks::new(vault.tag_icons(), vault.tag_colors()))
            .unwrap_or_default()
    }

    /// Every tag path in use, for the editor's suggestions and the tag picker.
    pub(super) fn tag_paths(&self) -> Vec<String> {
        self.tag_nodes().into_iter().map(|node| node.path).collect()
    }

    /// Shows the items with this tag or one under it.
    pub(super) fn open_tag(&mut self, path: String, cx: &mut Context<Self>) {
        self.organize.tag = Some(path);
        self.set_category(Category::Tag, cx);
    }

    /// The list's title while a tag is open.
    pub(super) fn tag_title(&self) -> SharedString {
        self.organize.tag.clone().unwrap_or_default().into()
    }

    /// The sidebar's tag rows (`nodes`: the vault's tag tree with its icons): each tag under its
    /// parent, folded ones hiding their children (`keycove_core::organize::shown_tags`). The tree
    /// starts open; the folded tags are kept in the settings, so they stay folded.
    pub(super) fn tag_rows(&self, nodes: &[TagNode], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let view = cx.weak_entity();
        let open = (self.category == Category::Tag).then(|| self.organize.tag.as_deref().map(str::to_lowercase)).flatten();
        let mut rows = Vec::new();
        let folded_tags: HashSet<String> = self.settings.folded_tags.iter().map(|path| path.to_lowercase()).collect();
        for node in organize::shown_tags(nodes, &self.settings.folded_tags) {
            let key = node.path.to_lowercase();
            let look = tag_icons::Look::of(node.icon.as_deref(), node.color.as_deref());
            let folded = folded_tags.contains(&key);
            let on = open.as_deref() == Some(key.as_str());
            let path = node.path.clone();
            let toggle = node.has_children.then(|| {
                let path = node.path.clone();
                theme::tabbable(div().id(SharedString::from(format!("tag-fold-{key}"))))
                    .size(px(20.))
                    .flex_shrink_0()
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(|style| style.bg(theme::hover()))
                    .child(icon(if folded { "ChevronRight" } else { "ChevronDown" }, MUTE, 12.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        // The shared rule: folded when it wasn't, else open (any case).
                        this.set_setting(cx, |settings| settings.folded_tags = organize::toggle_folded(&settings.folded_tags, &path));
                    }))
            });
            let (new_view, rename_view, icon_view, delete_view) = (view.clone(), view.clone(), view.clone(), view.clone());
            let (new_path, rename_path, icon_path, delete_path) = (path.clone(), path.clone(), path.clone(), path.clone());
            rows.push(
                theme::nav_row_tinted(SharedString::from(format!("nav-tag-{key}")), look.glyph, look.own(), node.name.clone(), on)
                    .h(px(30.))
                    .pl(px(12. + node.depth as f32 * 14.))
                    .children(toggle)
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(if on { DIM } else { MUTE }))
                            .child(node.count.to_string()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.open_tag(path.clone(), cx)))
                    .context_menu(move |menu, _, _| {
                        let (new_view, rename_view, icon_view, delete_view) = (new_view.clone(), rename_view.clone(), icon_view.clone(), delete_view.clone());
                        let (new_path, rename_path, icon_path, delete_path) = (new_path.clone(), rename_path.clone(), icon_path.clone(), delete_path.clone());
                        menu.item(PopupMenuItem::new(t("New tag inside…")).on_click(move |_, window, cx| {
                            let _ = new_view.update(cx, |this, cx| this.ask_new_tag(Some(new_path.clone()), window, cx));
                        }))
                        .separator()
                        .item(PopupMenuItem::new(t("Rename tag")).on_click(move |_, window, cx| {
                            let _ = rename_view.update(cx, |this, cx| this.ask_rename_tag(rename_path.clone(), window, cx));
                        }))
                        .item(PopupMenuItem::new(t("Icon and color…")).on_click(move |_, _, cx| {
                            let _ = icon_view.update(cx, |this, cx| this.ask_tag_icon(icon_path.clone(), cx));
                        }))
                        .item(PopupMenuItem::new(t("Delete tag")).on_click(move |_, _, cx| {
                            let _ = delete_view.update(cx, |this, cx| {
                                this.organize.ask = Some(Ask::DeleteTag { path: delete_path.clone() });
                                cx.notify();
                            });
                        }))
                    })
                    .into_any_element(),
            );
        }
        rows
    }

    /// The sidebar's Tags heading, with the + that makes a new tag.
    pub(super) fn tags_heading(&self, heading: gpui::Div, cx: &mut Context<Self>) -> AnyElement {
        heading
            .flex()
            .items_center()
            .child(div().flex_1())
            .child(
                theme::tabbable(div().id("new-tag"))
                    .size(px(18.))
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|style| style.bg(theme::hover()))
                    .child(icon("Plus", MUTE, 12.))
                    .on_click(cx.listener(|this, _, window, cx| this.ask_new_tag(None, window, cx))),
            )
            .into_any_element()
    }

    /// Asks for a new tag's name and icon; inside `parent` when given ("Parent/" typed already).
    pub(super) fn ask_new_tag(&mut self, parent: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(t("Name, or Parent/Name for a sub-tag"));
            if let Some(parent) = parent {
                state.set_value(format!("{}/", organize::clean_tag(&parent)), window, cx);
            }
            state
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| match event {
            InputEvent::PressEnter { .. } => this.answer_ask(cx),
            InputEvent::Change => {
                // A new name may well be free: the "already exists" line waits for the next try.
                if let Some(Ask::NewTag { exists, .. }) = &mut this.organize.ask
                    && *exists
                {
                    *exists = false;
                    cx.notify();
                }
            }
            _ => {}
        });
        self.organize.ask = Some(Ask::NewTag { input, icon: None, color: None, exists: false, _subscription: subscription });
        cx.notify();
    }

    /// Makes the tag `path` (cleaned) with `icon` and `color`, for every device, and opens its
    /// list. `false` when the tree already has that tag.
    fn create_tag(&mut self, path: &str, icon: Option<&str>, color: Option<&str>, cx: &mut Context<Self>) -> bool {
        let Some(vault) = self.vault.as_mut() else { return true };
        match vault.create_tag(path) {
            Ok(true) => {}
            Ok(false) => return false,
            Err(error) => {
                self.notify_toast(tr!("Couldn’t save: {error}", error), cx);
                return true;
            }
        }
        let saved = [icon.map(|icon| vault.set_tag_icon(path, Some(icon))), color.map(|color| vault.set_tag_color(path, Some(color)))];
        if let Some(error) = saved.into_iter().flatten().find_map(Result::err) {
            self.notify_toast(tr!("Couldn’t save: {error}", error), cx);
        }
        // The levels above it open, so its row shows.
        let key = organize::tag_key(path);
        let folded: Vec<String> = self
            .settings
            .folded_tags
            .iter()
            .filter(|folded| !key.starts_with(&format!("{}/", organize::tag_key(folded))))
            .cloned()
            .collect();
        if folded.len() != self.settings.folded_tags.len() {
            self.set_setting(cx, |settings| settings.folded_tags = folded);
        }
        self.notify_toast(t("Tag created"), cx);
        self.open_tag(path.to_owned(), cx);
        true
    }

    /// In place of the list while the open tag has no items: what it means, and the way to fill it.
    pub(super) fn empty_tag_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let look = self.tag_looks().of(self.organize.tag.as_deref().unwrap_or_default());
        // The tile takes the tag's colour, faint, like the accent's when it has none.
        let tile = look.own().unwrap_or_else(theme::accent);
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .pb(px(48.))
            .child(
                div()
                    .size(px(44.))
                    .mb(px(6.))
                    .rounded(px(14.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(theme::alpha(tile, 0.12))
                    .child(look.icon(accent_text(), 20.)),
            )
            .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(rgb(DIM)).child(t("No items with this tag yet")))
            .child(
                div()
                    .mt(px(8.))
                    .flex()
                    .gap(px(8.))
                    .child(
                        primary_button("tag-empty-add", t("New item"))
                            .h(px(30.))
                            .px(px(12.))
                            .text_size(px(12.))
                            .child(icon("Plus", theme::ON_ACCENT, 12.))
                            .flex_row_reverse()
                            // A new item from a tag's list starts with that tag.
                            .on_click(cx.listener(|this, _, window, cx| this.open_editor(None, window, cx))),
                    )
                    .child(
                        theme::secondary_button("tag-empty-existing")
                            .h(px(30.))
                            .px(px(12.))
                            .text_size(px(12.))
                            .child(icon("SquareCheck", DIM, 12.))
                            .child(t("Choose existing"))
                            .on_click(cx.listener(|this, _, window, cx| this.ask_pick_items(window, cx))),
                    ),
            )
            .into_any_element()
    }

    /// The tag list's New menu, under its button: a new item with the tag, or existing ones.
    pub(super) fn render_add_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.organize.add_menu || self.category != Category::Tag {
            return None;
        }
        let entry = |id: &'static str, glyph: &'static str, label: &'static str| {
            theme::tabbable(div().id(id))
                .flex()
                .items_center()
                .gap(px(9.))
                .h(px(32.))
                .px(px(10.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(12.5))
                .hover(|style| style.bg(theme::hover()))
                .child(icon(glyph, DIM, 13.))
                .child(label)
        };
        Some(
            theme::float_pane()
                .absolute()
                .top(px(46.))
                .right(px(14.))
                .w(px(220.))
                .p(px(4.))
                .rounded(px(10.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .occlude()
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.organize.add_menu = false;
                    cx.notify();
                }))
                .child(entry("tag-add-new", "Plus", t("New item")).on_click(cx.listener(|this, _, window, cx| {
                    this.organize.add_menu = false;
                    this.open_editor(None, window, cx);
                })))
                .child(entry("tag-add-existing", "SquareCheck", t("Choose existing")).on_click(cx.listener(|this, _, window, cx| this.ask_pick_items(window, cx))))
                .into_any_element(),
        )
    }

    fn ask_rename_tag(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(t("Use / to nest: Work/Servers"));
            state.set_value(path.clone(), window, cx);
            state
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.answer_ask(cx);
            }
        });
        self.organize.ask = Some(Ask::RenameTag { path, input, _subscription: subscription });
        cx.notify();
    }

    fn ask_tag_icon(&mut self, path: String, cx: &mut Context<Self>) {
        self.organize.ask = Some(Ask::TagIcon { path });
        cx.notify();
    }

    /// Gives the tag `path` the icon `icon` (`None`: back to the tag glyph), for every device.
    fn set_tag_icon(&mut self, path: &str, icon: Option<&str>, cx: &mut Context<Self>) {
        self.organize.ask = None;
        let Some(vault) = self.vault.as_mut() else { return };
        if let Err(error) = vault.set_tag_icon(path, icon) {
            self.notify_toast(tr!("Couldn’t save: {error}", error), cx);
        }
        cx.notify();
    }

    /// Draws the tag `path`'s icon in `color` (`None`: the usual colour), for every device. The
    /// dialog stays open, so an icon can be chosen next.
    fn set_tag_color(&mut self, path: &str, color: Option<&str>, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_mut() else { return };
        if let Err(error) = vault.set_tag_color(path, color) {
            self.notify_toast(tr!("Couldn’t save: {error}", error), cx);
        }
        cx.notify();
    }

    /// The folded tags, the start screen and last place, and the tag list open now, after `from`
    /// was renamed to `to` (or deleted, `to` empty): the tag and those under it move along or go
    /// (`keycove_core::organize::{rename_paths, moved_path}`).
    fn follow_tag(&mut self, from: &str, to: &str, cx: &mut Context<Self>) {
        let folded = organize::rename_paths(&self.settings.folded_tags, from, to);
        if folded != self.settings.folded_tags {
            self.set_setting(cx, |settings| settings.folded_tags = folded);
        }
        self.follow_tag_start(from, to);
        let Some(open) = self.organize.tag.clone().filter(|_| self.category == Category::Tag) else {
            return;
        };
        match organize::moved_path(&open, from, to) {
            Some(moved) => self.organize.tag = Some(moved),
            None => self.set_category(Category::All, cx),
        }
    }

    // The archive.

    /// Moves an item to the archive or brings it back.
    pub(super) fn set_archived(&mut self, id: ItemId, archived: bool, cx: &mut Context<Self>) {
        if let Some(vault) = self.vault.as_mut()
            && let Err(error) = vault.edit_overview(id, |overview| overview.set_archived(archived))
        {
            self.notify_toast(tr!("Couldn’t save: {error}", error), cx);
            return;
        }
        self.organize.marked.retain(|marked| *marked != id);
        self.let_go_of_hidden(cx);
        self.notify_toast(if archived { t("Moved to the archive") } else { t("Back from the archive") }, cx);
    }

    /// Over an archived item's details: why it is missing from the lists, and the way back.
    pub(super) fn archived_banner(&self, id: ItemId, cx: &mut Context<Self>) -> AnyElement {
        let color = accent_text();
        div()
            .flex()
            .items_center()
            .gap(px(9.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(8.))
            .bg(theme::alpha(theme::accent(), 0.10))
            .border_1()
            .border_color(theme::alpha(theme::accent(), 0.30))
            .child(icon("Archive", color, 14.))
            .child(div().flex_1().text_size(px(12.5)).text_color(rgb(TEXT)).child(t("In the archive: left out of lists, search, autofill and the audit.")))
            .child(
                theme::secondary_button("unarchive")
                    .h(px(28.))
                    .child(icon("Archive", DIM, 13.))
                    .child(t("Unarchive"))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_archived(id, false, cx))),
            )
            .into_any_element()
    }

    // Renewal reminders.

    /// Every item's reminder, by item; worked out once per change of the vault (or hour).
    pub(super) fn renewal_states(&self) -> Renewals {
        let Some(vault) = self.vault.as_ref() else {
            return Rc::default();
        };
        let now = keycove_core::now_ms();
        let entries = vault.entries();
        let key = (
            entries.len(),
            entries.iter().fold(0i64, |sum, entry| sum.wrapping_add(entry.revision)),
            entries.iter().filter(|entry| entry.locked).count(),
            now / HOUR_MS,
        );
        if let Some((known, states)) = &*self.organize.renewals.borrow()
            && *known == key
        {
            return states.clone();
        }
        let states: Renewals = Rc::new(organize::renewals(vault, now).unwrap_or_default().into_iter().collect());
        *self.organize.renewals.borrow_mut() = Some((key, states.clone()));
        states
    }

    /// The clock at the end of a list row whose reminder is due (red) or soon (amber).
    pub(super) fn renewal_tag(&self, id: ItemId) -> Option<AnyElement> {
        let renewal = *self.renewal_states().get(&id)?;
        let color = if renewal.due() {
            DANGER
        } else if renewal.soon() {
            WARN
        } else {
            return None;
        };
        Some(glyph_tag("Clock", color).into_any_element())
    }

    /// Starts the item's reminder over from now.
    pub(super) fn mark_renewed(&mut self, id: ItemId, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        match organize::mark_renewed(vault, id, keycove_core::now_ms()) {
            Ok(()) => {
                self.load_renewals();
                self.notify_toast(t("Marked renewed"), cx);
            }
            Err(error) => self.notify_toast(tr!("Couldn’t save: {error}", error), cx),
        }
    }

    /// The detail's reminder row: when it is due, and the button that starts it over.
    pub(super) fn renewal_row(&self, id: ItemId, overview: &Overview, details: &Details, cx: &mut Context<Self>) -> Option<AnyElement> {
        let renewal = organize::renewal(overview, Some(details), keycove_core::now_ms())?;
        let (text, color) = renewal_words(&renewal);
        let value = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .child(icon("Clock", color, 13.))
            .child(div().text_color(rgb(color)).child(text))
            .child(div().text_size(px(11.5)).text_color(rgb(MUTE)).child(format!("· {}", tr!("Every {days} days", days = renewal.every_days))));
        let mark = theme::secondary_button("mark-renewed")
            .h(px(28.))
            .child(icon("Check", DIM, 13.))
            .child(t("Mark renewed"))
            .on_click(cx.listener(move |this, _, _, cx| this.mark_renewed(id, cx)))
            .into_any_element();
        Some(row(t("Renewal reminder"), value, vec![mark]))
    }

    /// The detail's tags, each a chip that opens its tag's list.
    pub(super) fn tags_row(&self, tags: &[String], cx: &mut Context<Self>) -> Option<AnyElement> {
        let tags = organize::clean_tags(tags);
        if tags.is_empty() {
            return None;
        }
        let looks = self.tag_looks();
        let chips = tags.into_iter().enumerate().map(|(index, tag)| {
            let path = tag.clone();
            let look = looks.of(&tag);
            theme::tabbable(div().id(SharedString::from(format!("detail-tag-{index}"))))
                .flex()
                .items_center()
                .gap(px(5.))
                .h(px(24.))
                .px(px(8.))
                .rounded(px(6.))
                .bg(theme::raised())
                .border_1()
                .border_color(theme::edge())
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .hover(|style| style.bg(theme::hover()))
                .child(look.icon(accent_text(), 11.))
                .child(tag)
                .on_click(cx.listener(move |this, _, _, cx| this.open_tag(path.clone(), cx)))
        });
        Some(row(t("Tags"), div().pt(px(2.)).flex().flex_wrap().gap(px(6.)).children(chips), Vec::new()))
    }

    // Choosing many items.

    /// The list's items in the order shown (a site's logins together, cards under their banks).
    fn shown_order(&self, cx: &Context<Self>) -> Vec<ItemId> {
        let ids = self.visible(cx);
        if self.category == Category::Kind(ItemKind::Card) {
            return self.card_groups(&ids).into_iter().flat_map(|(_, members)| members).collect();
        }
        self.list_lines(&ids, cx)
            .into_iter()
            .flat_map(|line| match line {
                ListLine::Item(id) | ListLine::Member(id) => vec![id],
                // An open group's logins follow it on their own lines.
                ListLine::Site { ids, open, .. } => if open { Vec::new() } else { ids },
            })
            .collect()
    }

    /// The chosen items the list still shows (a search may have hidden some).
    pub(super) fn marked_shown(&self, cx: &Context<Self>) -> Vec<ItemId> {
        let shown = self.visible(cx);
        self.organize.marked.iter().copied().filter(|id| shown.contains(id)).collect()
    }

    /// Whether a row is among the chosen items, for its highlight.
    pub(super) fn is_marked(&self, ids: &[ItemId]) -> bool {
        self.marking() && ids.iter().any(|id| self.organize.marked.contains(id))
    }

    /// Whether items are being chosen (two or more, or started with "Select"): the rows show their boxes.
    pub(super) fn marking(&self) -> bool {
        self.organize.choosing || self.organize.marked.len() > 1
    }

    /// A row's "Select": starts choosing with its items (added, never let go of).
    fn start_choosing(&mut self, ids: &[ItemId], cx: &mut Context<Self>) {
        self.organize.choosing = true;
        for id in ids {
            if !self.organize.marked.contains(id) {
                self.organize.marked.push(*id);
            }
        }
        self.organize.anchor = ids.first().copied();
        cx.notify();
    }

    /// A list row's box while items are being chosen: ticked when all of `ids` are, a dash when
    /// some are (a site's group). A click chooses them all or lets them go.
    pub(super) fn mark_box(&self, id: SharedString, ids: Vec<ItemId>, cx: &Context<Self>) -> AnyElement {
        let chosen = ids.iter().filter(|id| self.organize.marked.contains(id)).count();
        let state = if chosen == 0 {
            Check::Off
        } else if chosen == ids.len() {
            Check::On
        } else {
            Check::Some
        };
        theme::tabbable(div().id(id))
            .flex_shrink_0()
            .p(px(3.))
            .cursor_pointer()
            .child(check_box(state, false))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.click_row(&ids, Modifiers::secondary_key(), cx);
            }))
            .into_any_element()
    }

    /// What a row's menu acts on: the chosen items when the row is among them, else its own.
    fn menu_targets(&self, ids: &[ItemId], cx: &Context<Self>) -> Vec<ItemId> {
        if self.marking() && ids.iter().any(|id| self.organize.marked.contains(id)) {
            self.marked_shown(cx)
        } else {
            ids.to_vec()
        }
    }

    /// Whether any of a row's items (or the chosen ones, when it is among them) has a tag to take off.
    fn menu_has_tags(&self, ids: &[ItemId]) -> bool {
        let Some(vault) = self.vault.as_ref() else { return false };
        let chosen = self.marking() && ids.iter().any(|id| self.organize.marked.contains(id));
        let ids = if chosen { self.organize.marked.as_slice() } else { ids };
        ids.iter().any(|id| vault.entry(*id).is_some_and(|entry| !entry.overview.tags.is_empty()))
    }

    /// A list row clicked with Ctrl (Cmd) or Shift chooses items; `false` for a plain click, which
    /// opens the row as before (and lets go of the chosen ones).
    pub(super) fn click_row(&mut self, ids: &[ItemId], modifiers: Modifiers, cx: &mut Context<Self>) -> bool {
        let Some(&first) = ids.first() else {
            return false;
        };
        if modifiers.shift {
            let order = self.shown_order(cx);
            let anchor = self.organize.anchor.or(self.selected).or_else(|| {
                let site = self.selected_site.as_deref()?;
                order.iter().copied().find(|id| self.site_of(*id).as_deref() == Some(site))
            });
            let mut positions: Vec<usize> = ids.iter().filter_map(|id| order.iter().position(|shown| shown == id)).collect();
            positions.extend(anchor.and_then(|anchor| order.iter().position(|shown| *shown == anchor)));
            if let (Some(&low), Some(&high)) = (positions.iter().min(), positions.iter().max()) {
                self.organize.marked = order[low..=high].to_vec();
            }
        } else if modifiers.secondary() || self.organize.choosing {
            // The row open now is the first one chosen (not while choosing from "Select": that
            // chose its own row).
            if self.organize.marked.is_empty() && !self.organize.choosing {
                match (self.selected, self.selected_site.clone()) {
                    (Some(id), _) => self.organize.marked.push(id),
                    (None, Some(site)) => {
                        self.organize.marked = self.shown_order(cx).into_iter().filter(|id| self.site_of(*id).as_deref() == Some(site.as_str())).collect();
                    }
                    _ => {}
                }
            }
            if ids.iter().all(|id| self.organize.marked.contains(id)) {
                self.organize.marked.retain(|id| !ids.contains(id));
            } else {
                for id in ids {
                    if !self.organize.marked.contains(id) {
                        self.organize.marked.push(*id);
                    }
                }
            }
            self.organize.anchor = Some(first);
        } else {
            self.organize.marked.clear();
            self.organize.anchor = Some(first);
            return false;
        }
        cx.notify();
        true
    }

    /// Ctrl (Cmd)+A chooses every item of the list; Esc lets them go. Only while the list has the
    /// focus: in a text field these keys are the field's.
    pub(super) fn list_keys(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        // A dialog open over the list has these keys.
        if self.organize.ask.is_some() {
            if keys.key == "escape" {
                cx.stop_propagation();
                self.close_ask(cx);
            }
            return;
        }
        if keys.key == "escape" && (!self.organize.marked.is_empty() || self.organize.choosing) {
            cx.stop_propagation();
            self.clear_marks(cx);
        } else if keys.key == "a" && keys.modifiers.secondary() && !keys.modifiers.shift && !keys.modifiers.alt {
            cx.stop_propagation();
            self.mark_all(cx);
        }
    }

    fn mark_all(&mut self, cx: &mut Context<Self>) {
        self.organize.marked = self.shown_order(cx);
        cx.notify();
    }

    pub(super) fn clear_marks(&mut self, cx: &mut Context<Self>) {
        self.organize.marked.clear();
        self.organize.choosing = false;
        cx.notify();
    }

    /// Does `action` to every chosen item the list shows.
    fn bulk(&mut self, action: Bulk, cx: &mut Context<Self>) {
        let ids = self.marked_shown(cx);
        self.bulk_on(&ids, action, cx);
    }

    /// Does `action` to `ids`.
    fn bulk_on(&mut self, ids: &[ItemId], action: Bulk, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        match organize::apply(vault, ids, &action) {
            Ok(changed) => self.notify_toast(tr!("{count} {count|item|items} updated", count = changed), cx),
            Err(error) => self.notify_toast(tr!("Couldn’t save: {error}", error), cx),
        }
        // Archived, trashed or restored, they have left this list.
        if matches!(action, Bulk::Archive(_) | Bulk::Trash(_)) {
            self.organize.marked.clear();
            self.organize.choosing = false;
        }
        self.let_go_of_hidden(cx);
        cx.notify();
    }

    /// After items left the list: the open one goes too if it was among them (a site stays open
    /// while the list still has its logins), and the list's first takes its place.
    fn let_go_of_hidden(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.selected
            && !self.visible(cx).contains(&id)
        {
            self.select(None, cx);
        }
        self.select_first_visible(cx);
    }

    pub(super) fn ask_bulk_tag(&mut self, add: bool, ids: Vec<ItemId>, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("Pick or type a tag")));
        if add {
            input.update(cx, |input, cx| input.focus(window, cx));
        }
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.answer_ask(cx);
            } else {
                cx.notify();
            }
        });
        self.organize.ask = Some(Ask::BulkTag { add, ids, input, _subscription: subscription });
        cx.notify();
    }

    /// A tag picked in the tag dialog: added to its items or taken off them.
    fn bulk_tag(&mut self, add: bool, ids: &[ItemId], tag: String, cx: &mut Context<Self>) {
        if organize::clean_tag(&tag).is_empty() {
            return;
        }
        self.organize.ask = None;
        self.bulk_on(ids, if add { Bulk::AddTag(tag) } else { Bulk::RemoveTag(tag) }, cx);
    }

    /// The dialog's main button (or Enter in its field).
    pub(super) fn answer_ask(&mut self, cx: &mut Context<Self>) {
        let Some(ask) = self.organize.ask.take() else {
            return;
        };
        match ask {
            Ask::NewTag { input, icon, color, exists, _subscription } => {
                let path = organize::clean_tag(&input.read(cx).value());
                if path.is_empty() {
                    self.organize.ask = Some(Ask::NewTag { input, icon, color, exists, _subscription });
                    return;
                }
                if !self.create_tag(&path, icon, color, cx) {
                    self.organize.ask = Some(Ask::NewTag { input, icon, color, exists: true, _subscription });
                    cx.notify();
                    return;
                }
            }
            Ask::RenameTag { path, input, _subscription } => {
                let to = input.read(cx).value().to_string();
                // Emptied, the field would take the tag off everything: that is Delete's job.
                if organize::clean_tag(&to).is_empty() {
                    self.organize.ask = Some(Ask::RenameTag { path, input, _subscription });
                    return;
                }
                let Some(vault) = self.vault.as_mut() else { return };
                match organize::rename_tag(vault, &path, &to) {
                    Ok(_) => {
                        self.follow_tag(&path, &to, cx);
                        self.notify_toast(t("Tag renamed"), cx);
                    }
                    Err(error) => self.notify_toast(tr!("Couldn’t save: {error}", error), cx),
                }
            }
            Ask::DeleteTag { path } => {
                let Some(vault) = self.vault.as_mut() else { return };
                match organize::delete_tag(vault, &path) {
                    Ok(_) => {
                        self.follow_tag(&path, "", cx);
                        self.notify_toast(t("Tag deleted"), cx);
                    }
                    Err(error) => self.notify_toast(tr!("Couldn’t save: {error}", error), cx),
                }
            }
            // Its cells answer it themselves.
            ask @ Ask::TagIcon { .. } => {
                self.organize.ask = Some(ask);
                return;
            }
            Ask::BulkTag { add, ids, input, _subscription } => {
                let tag = input.read(cx).value().to_string();
                if organize::clean_tag(&tag).is_empty() {
                    self.organize.ask = Some(Ask::BulkTag { add, ids, input, _subscription });
                    return;
                }
                self.bulk_tag(add, &ids, tag, cx);
            }
            Ask::PickItems(pick) => {
                if pick.picked.is_empty() {
                    self.organize.ask = Some(Ask::PickItems(pick));
                    return;
                }
                self.add_picked(&pick, cx);
            }
            Ask::BulkTrash => self.bulk(Bulk::Trash(true), cx),
            Ask::EmptyTrash => {
                let Some(vault) = self.vault.as_mut() else { return };
                // Not the items of a locked protected section: they wait until it opens.
                match vault.empty_trash() {
                    Ok(count) => {
                        self.selected = None;
                        self.notify_toast(tr!("Deleted {count} {count|item|items} for good", count), cx);
                    }
                    Err(error) => self.notify_toast(tr!("Couldn’t save: {error}", error), cx),
                }
            }
        }
        self.select_first_visible(cx);
        cx.notify();
    }

    /// Asks before deleting everything in the trash.
    pub(super) fn ask_empty_trash(&mut self, cx: &mut Context<Self>) {
        self.organize.ask = Some(Ask::EmptyTrash);
        cx.notify();
    }

    pub(super) fn close_ask(&mut self, cx: &mut Context<Self>) {
        self.organize.ask = None;
        cx.notify();
    }

    /// In place of the detail while two or more items are chosen: what can be done to them all,
    /// and which they are.
    pub(super) fn render_bulk(&self, cx: &mut Context<Self>) -> AnyElement {
        let ids = self.marked_shown(cx);
        let vault = self.vault();
        let in_trash = self.category == Category::Trash;
        let in_archive = self.category == Category::Archive;
        let action = |id: &'static str, glyph: &'static str, label: &'static str| {
            theme::secondary_button(id).h(px(32.)).child(icon(glyph, DIM, 13.)).child(label)
        };
        let mut actions: Vec<AnyElement> = Vec::new();
        if in_trash {
            actions.push(action("bulk-restore", "Refresh", t("Restore")).on_click(cx.listener(|this, _, _, cx| this.bulk(Bulk::Trash(false), cx))).into_any_element());
        } else {
            actions.push(action("bulk-favorite", "StarFilled", t("Favorite")).on_click(cx.listener(|this, _, _, cx| this.bulk(Bulk::Favorite(true), cx))).into_any_element());
            actions.push(action("bulk-unfavorite", "Star", t("Unfavorite")).on_click(cx.listener(|this, _, _, cx| this.bulk(Bulk::Favorite(false), cx))).into_any_element());
            actions.push(
                action("bulk-add-tag", "Tag", t("Add tag"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        let ids = this.marked_shown(cx);
                        this.ask_bulk_tag(true, ids, window, cx);
                    }))
                    .into_any_element(),
            );
            let any_tags = ids.iter().any(|id| vault.entry(*id).is_some_and(|entry| !entry.overview.tags.is_empty()));
            if any_tags {
                actions.push(
                    action("bulk-remove-tag", "Minus", t("Remove tag"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            let ids = this.marked_shown(cx);
                            this.ask_bulk_tag(false, ids, window, cx);
                        }))
                        .into_any_element(),
                );
            }
            actions.push(
                action("bulk-archive", "Archive", if in_archive { t("Unarchive") } else { t("Move to archive") })
                    .on_click(cx.listener(move |this, _, _, cx| this.bulk(Bulk::Archive(!in_archive), cx)))
                    .into_any_element(),
            );
            actions.push(
                theme::secondary_button("bulk-trash")
                    .h(px(32.))
                    .text_color(rgb(DANGER))
                    .child(icon("Trash", DANGER, 13.))
                    .child(t("Move to trash"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.organize.ask = Some(Ask::BulkTrash);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        let rows = ids.iter().filter_map(|id| {
            let overview = &vault.entry(*id)?.overview;
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(14.))
                    .py(px(8.))
                    .child(item_badge(overview, 28.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(one_line(overview.title.clone()).text_size(px(13.)).font_weight(FontWeight::MEDIUM))
                            .when(!overview.subtitle.is_empty(), |text| text.child(one_line(overview.subtitle.clone()).text_size(px(11.5)).text_color(rgb(MUTE)))),
                    )
                    .when(overview.favorite, |row| row.child(icon("StarFilled", WARN, 12.)))
                    .into_any_element(),
            )
        });
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(24.))
                    .pt(px(20.))
                    .pb(px(12.))
                    .child(
                        div()
                            .size(px(40.))
                            .rounded(px(10.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(theme::alpha(theme::accent(), 0.14))
                            .child(icon("SquareCheck", accent_text(), 19.)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(tr!("{count} selected", count = ids.len())))
                            .child(div().text_size(px(12.)).text_color(rgb(MUTE)).child(t("Ctrl-click or Shift-click rows to choose more. Esc lets them go."))),
                    )
                    .child(
                        theme::secondary_button("bulk-all")
                            .child(t("Select all"))
                            .on_click(cx.listener(|this, _, _, cx| this.mark_all(cx))),
                    )
                    .child(icon_button("bulk-clear", "X", DIM).on_click(cx.listener(|this, _, _, cx| this.clear_marks(cx)))),
            )
            .child(div().px(px(24.)).pb(px(14.)).flex().flex_wrap().gap(px(8.)).children(actions))
            .child(
                div()
                    .id("bulk-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .px(px(24.))
                    .pb(px(16.))
                    .child(theme::well().flex().flex_col().py(px(4.)).children(rows)),
            )
            .into_any_element()
    }

    /// Development: tags, an archived item and reminders on the sample vault, and `page` shown
    /// (`organize`, `organize-detail`, `organize-bulk`, `organize-archive`, `organize-audit`,
    /// `organize-audit-list`, `organize-edit`, `organize-rename`, `organize-trash`, `organize-icon`,
    /// `organize-groups`, `organize-groups-mark`, `organize-menu`, `organize-pick`).
    #[cfg(debug_assertions)]
    pub(super) fn demo_organize(&mut self, page: &str, window: &mut Window, cx: &mut Context<Self>) {
        const DAY_MS: i64 = 24 * HOUR_MS;
        let find = |this: &Self, title: &str| this.vault().entries().iter().find(|entry| entry.overview.title == title).map(|entry| entry.id);
        let now = keycove_core::now_ms();
        // Title, tags, reminder (every so many days, made that many days ago), archived.
        type Plan<'a> = (&'a str, &'a [&'a str], Option<(u32, i64)>, bool);
        let plan: [Plan; 7] = [
            ("GitHub", &["Work/Dev"], Some((90, 95)), false),
            ("Cloudflare", &["Work/Servers"], Some((90, 86)), false),
            ("Google", &["Personal", "Work/Dev"], None, false),
            ("Discord", &["Personal/Games"], None, false),
            ("Riot Games", &["Personal/Games"], Some((180, 20)), false),
            ("İŞKUR e-Şube", &["Government"], None, true),
            ("e-Devlet", &["Government"], None, false),
        ];
        for (title, tags, renew, archived) in plan {
            let Some(id) = find(self, title) else { continue };
            if let Some(vault) = self.vault.as_mut() {
                let _ = vault.edit_overview(id, |overview| {
                    overview.tags = tags.iter().map(|tag| (*tag).to_owned()).collect();
                    overview.set_archived(archived);
                    if let Some((every, age)) = renew {
                        overview.set_renew_every_days(Some(every));
                        overview.created_at = now - age * DAY_MS;
                        overview.set_marked_renewed_at(None);
                    }
                });
            }
        }
        if let Some(vault) = self.vault.as_mut() {
            for (tag, glyph) in [("Work", "work"), ("Personal/Games", "game"), ("Government", "government")] {
                let _ = vault.set_tag_icon(tag, Some(glyph));
            }
            for (tag, color) in [("Work", "blue"), ("Work/Dev", "green"), ("Personal/Games", "purple"), ("Government", "red")] {
                let _ = vault.set_tag_color(tag, Some(color));
            }
        }
        // A second account on two sites, for the site groups.
        if page.starts_with("organize-groups") || page == "organize-pick" {
            let githubs = self.vault().entries().iter().filter(|entry| entry.overview.title == "GitHub").count();
            if let (1, Some(vault)) = (githubs, self.vault.as_mut()) {
                crate::demo::login(vault, "GitHub", "xacnio-work", "github.com", "gh_Work-2026!", None, false);
                crate::demo::login(vault, "Google", "alperen.work@example.com", "accounts.google.com", "g00gle-Work-Pass!", None, false);
                crate::demo::login(vault, "Google", "alperen.old@example.com", "mail.google.com", "g00gle-Old-Pass!", None, false);
            }
        }
        let github = find(self, "GitHub");
        match page {
            "organize-detail" => {
                self.set_category(Category::All, cx);
                self.select(github, cx);
            }
            "organize-edit" => {
                // A short form, so its tags and reminder show without scrolling.
                let note = find(self, "Discord yedek kodları");
                if let (Some(id), Some(vault)) = (note, self.vault.as_mut()) {
                    let _ = vault.edit_overview(id, |overview| {
                        overview.tags = vec!["Personal/Games".into()];
                        overview.set_renew_every_days(Some(365));
                    });
                }
                self.set_category(Category::All, cx);
                self.open_editor(note, window, cx);
                if let Some(editor) = self.editor.clone() {
                    editor.update(cx, |editor, cx| editor.demo_tag_typing("wo", window, cx));
                }
            }
            "organize-bulk" | "organize-trash" => {
                self.set_category(Category::All, cx);
                self.organize.marked = self.shown_order(cx).into_iter().take(3).collect();
                if page == "organize-trash" {
                    self.organize.ask = Some(Ask::BulkTrash);
                }
            }
            "organize-archive" => self.set_category(Category::Archive, cx),
            // The site with the most logins opened in the list, one of them shown.
            "organize-groups" | "organize-groups-mark" => {
                self.set_category(Category::All, cx);
                let mut counts: HashMap<String, Vec<ItemId>> = HashMap::new();
                for id in self.visible(cx) {
                    if let Some(site) = self.site_of(id) {
                        counts.entry(site).or_default().push(id);
                    }
                }
                if let Some((site, ids)) = counts.into_iter().max_by_key(|(_, ids)| ids.len()) {
                    self.set_site_open(&site, Some(true), cx);
                    if page == "organize-groups-mark" {
                        let loose: Vec<ItemId> = self.shown_order(cx).into_iter().filter(|id| self.site_of(*id).is_none()).take(2).collect();
                        self.organize.marked = ids.into_iter().take(1).chain(loose).collect();
                    } else {
                        self.select(ids.get(1).copied(), cx);
                    }
                }
            }
            "organize-menu" => {
                self.open_tag("Work".into(), cx);
                self.organize.add_menu = true;
            }
            // New in a tag's list: the kind grid, then (with `-note`) a note's form with the tag.
            "organize-new" | "organize-new-note" => {
                self.open_tag("Work/Dev".into(), cx);
                self.open_editor(None, window, cx);
                if page == "organize-new-note"
                    && let Some(editor) = self.editor.clone()
                {
                    editor.update(cx, |editor, cx| editor.demo_pick_kind(keycove_core::model::ItemKind::Note, window, cx));
                }
            }
            // The tag's picker, a site group open and some items chosen.
            "organize-pick" => {
                self.open_tag("Work".into(), cx);
                self.ask_pick_items(window, cx);
                let mut counts: HashMap<String, Vec<ItemId>> = HashMap::new();
                // Untagged ones, so the pick is not one the tag has already.
                for id in self.vault().entries().iter().filter(|entry| entry.overview.tags.is_empty()).map(|entry| entry.id).collect::<Vec<_>>() {
                    if let Some(site) = self.site_of(id) {
                        counts.entry(site).or_default().push(id);
                    }
                }
                let biggest = counts.into_iter().max_by_key(|(_, ids)| ids.len());
                let discord = find(self, "Discord");
                if let Some(pick) = self.item_pick_mut() {
                    if let Some((site, ids)) = biggest {
                        pick.picked.extend(ids.into_iter().take(1));
                        pick.open_site(site);
                    }
                    pick.picked.extend(discord);
                }
            }
            "organize-audit" | "organize-audit-list" => {
                self.set_category(Category::Audit, cx);
                self.audit_page_renewals_open(page == "organize-audit-list");
            }
            "organize-rename" => {
                self.open_tag("Work".into(), cx);
                self.ask_rename_tag("Work".into(), window, cx);
            }
            "organize-icon" => {
                self.open_tag("Work".into(), cx);
                self.ask_tag_icon("Work".into(), cx);
            }
            _ => {
                self.settings.folded_tags = vec!["personal".into()];
                self.open_tag("Work".into(), cx);
                self.select(github, cx);
            }
        }
        self.toast = None;
    }

    // The dialogs.

    pub(super) fn render_organize_ask(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ask = self.organize.ask.as_ref()?;
        let cancel = theme::secondary_button("ask-cancel")
            .flex_1()
            .h(px(36.))
            .justify_center()
            .child(t("Cancel"))
            .on_click(cx.listener(|this, _, _, cx| this.close_ask(cx)));
        let buttons = |confirm: AnyElement| div().mt(px(6.)).w_full().flex().gap(px(8.)).child(cancel).child(confirm).into_any_element();
        let confirm_listener = cx.listener(|this, _: &ClickEvent, _, cx| this.answer_ask(cx));
        let (glyph, color, title, text, body): (&str, u32, SharedString, Option<&'static str>, AnyElement) = match ask {
            Ask::NewTag { input, icon: picked, color: picked_color, exists, .. } => {
                let look = tag_icons::Look::of(*picked, *picked_color);
                let colors = tag_color_row("new-tag-colors", *picked_color, cx, |this, choice, cx| {
                    if let Some(Ask::NewTag { color, .. }) = &mut this.organize.ask {
                        *color = choice;
                        cx.notify();
                    }
                });
                let cells = tag_icons::choices().map(|(id, glyph)| {
                    let choice = (id != "tag").then_some(id);
                    tag_icon_cell(id, glyph, *picked, look.own()).on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Ask::NewTag { icon, .. }) = &mut this.organize.ask {
                            *icon = choice;
                            cx.notify();
                        }
                    }))
                });
                let label = |text: &'static str| div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(DIM)).child(text);
                (
                    look.glyph,
                    look.tint(accent_text()),
                    t("New tag").into(),
                    None,
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .child(label(t("Tag name")))
                        .child(Input::new(input).h(px(36.)).text_size(px(13.)))
                        .when(*exists, |column| column.child(div().text_size(px(11.5)).text_color(rgb(DANGER)).child(t("This tag already exists"))))
                        .child(label(t("Choose an icon")).mt(px(6.)))
                        .child(div().id("new-tag-icons").w_full().flex().flex_wrap().gap(px(8.)).children(cells))
                        .child(label(t("Color")).mt(px(6.)))
                        .child(colors)
                        .child(buttons(primary_button("ask-new-tag", t("Create")).flex_1().on_click(confirm_listener).into_any_element()))
                        .into_any_element(),
                )
            }
            Ask::RenameTag { input, .. } => (
                "Tag",
                accent_text(),
                t("Rename tag").into(),
                Some(t("The tags under it move with it.")),
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(DIM)).child(t("Tag name")))
                    .child(Input::new(input).h(px(36.)).text_size(px(13.)))
                    .child(buttons(primary_button("ask-rename", t("Save")).flex_1().on_click(confirm_listener).into_any_element()))
                    .into_any_element(),
            ),
            Ask::DeleteTag { path } => (
                "Trash",
                DANGER,
                t("Delete tag").into(),
                Some(t("The tag and the tags under it are taken off every item. The items stay.")),
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.))
                    .child(tag_chip(path.clone(), self.tag_looks().of(path)))
                    .child(buttons(danger_button("ask-delete-tag", t("Delete tag")).on_click(confirm_listener).into_any_element()))
                    .into_any_element(),
            ),
            Ask::TagIcon { path } => {
                let current = self.vault.as_ref().and_then(|vault| vault.tag_icon(path));
                let current = current.as_deref();
                let current_color = self.vault.as_ref().and_then(|vault| vault.tag_color(path));
                let look = tag_icons::Look::of(current, current_color.as_deref());
                let color_path = path.clone();
                let colors = tag_color_row("tag-colors", look.color.map(|color| color.id), cx, move |this, color, cx| {
                    this.set_tag_color(&color_path, color, cx)
                });
                let cells = tag_icons::choices().map(|(id, glyph)| {
                    let (path, picked) = (path.clone(), (id != "tag").then_some(id));
                    tag_icon_cell(id, glyph, current, look.own()).on_click(cx.listener(move |this, _, _, cx| this.set_tag_icon(&path, picked, cx)))
                });
                let reset_path = path.clone();
                (
                    look.glyph,
                    look.tint(accent_text()),
                    t("Icon and color").into(),
                    None,
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(10.))
                        .child(tag_chip(path.clone(), look))
                        .child(colors)
                        .child(div().id("tag-icons").w(px(376.)).flex().flex_wrap().gap(px(8.)).children(cells))
                        .child(
                            div().mt(px(6.)).w_full().flex().gap(px(8.)).child(cancel_only(cx)).child(
                                theme::secondary_button("tag-icon-default")
                                    .flex_1()
                                    .h(px(36.))
                                    .justify_center()
                                    .child(t("Default"))
                                    // The tag glyph in the usual colour again.
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_tag_color(&reset_path, None, cx);
                                        this.set_tag_icon(&reset_path, None, cx);
                                    })),
                            ),
                        )
                        .into_any_element(),
                )
            }
            Ask::BulkTrash => (
                "Trash",
                DANGER,
                tr!("Move {count} items to the trash?", count = self.marked_shown(cx).len()).into(),
                None,
                buttons(danger_button("ask-bulk-trash", t("Move to trash")).on_click(confirm_listener).into_any_element()),
            ),
            Ask::EmptyTrash => (
                "Trash",
                DANGER,
                t("Empty the trash?").into(),
                Some(t("Everything in the trash is deleted for good. This can’t be undone.")),
                buttons(danger_button("ask-empty-trash", t("Empty trash")).on_click(confirm_listener).into_any_element()),
            ),
            Ask::PickItems(pick) => ("Tag", accent_text(), t("Choose existing").into(), None, self.render_item_pick(pick, cx)),
            Ask::BulkTag { add, ids, input, .. } => {
                let add = *add;
                let targets = Rc::new(ids.clone());
                let typed = input.read(cx).value().trim().to_lowercase();
                // Adding offers every tag in use; taking off, those the chosen items have.
                let tags: Vec<String> = if add {
                    self.tag_paths()
                } else {
                    // The shared rule: whatever state the chosen items are in.
                    let vault = self.vault();
                    organize::tags_of_any(ids.iter().filter_map(|id| vault.entry(*id)).map(|entry| &entry.overview))
                };
                let looks = self.tag_looks();
                let chips = tags.into_iter().filter(|tag| typed.is_empty() || tag.to_lowercase().contains(&typed)).take(40).map(|tag| {
                    let picked = tag.clone();
                    let targets = targets.clone();
                    theme::choice(SharedString::from(format!("ask-tag-{tag}")), false)
                        .h(px(26.))
                        .child(looks.of(&tag).icon(MUTE, 11.))
                        .child(tag)
                        .on_click(cx.listener(move |this, _, _, cx| this.bulk_tag(add, &targets, picked.clone(), cx)))
                });
                (
                    "Tag",
                    accent_text(),
                    if add { t("Add tag") } else { t("Remove tag") }.into(),
                    None,
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .when(add, |column| column.child(Input::new(input).h(px(36.)).text_size(px(13.)).prefix(icon("Tag", MUTE, 13.))))
                        .child(
                            div()
                                .id("ask-tags")
                                .max_h(px(220.))
                                .overflow_y_scroll()
                                .flex()
                                .flex_wrap()
                                .justify_center()
                                .gap(px(6.))
                                .children(chips),
                        )
                        .child(if add {
                            buttons(primary_button("ask-add-tag", t("Add tag")).flex_1().on_click(confirm_listener).into_any_element())
                        } else {
                            div().mt(px(6.)).w_full().flex().child(cancel_only(cx)).into_any_element()
                        })
                        .into_any_element(),
                )
            }
        };
        let wide = matches!(ask, Ask::PickItems(_));
        let dialog = theme::float_pane()
            .id("organize-ask-dialog")
            .w(px(if wide { 480. } else { 420. }))
            .rounded(px(12.))
            .p(px(22.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .size(px(42.))
                    .rounded(px(10.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(theme::alpha(color, 0.14))
                    .child(icon(glyph, color, 19.)),
            )
            .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_center().child(title))
            .children(text.map(|text| div().text_center().text_size(px(12.)).line_height(px(18.)).text_color(rgb(DIM)).child(text)))
            .child(body);
        Some(
            div()
                .id("organize-ask")
                .absolute()
                .inset_0()
                .occlude()
                .child(theme::veil(true))
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.close_ask(cx);
                }))
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                        this.close_ask(cx);
                    }
                }))
                .child(crate::motion::enter(dialog, "organize-ask-pane", 6.))
                .into_any_element(),
        )
    }

    /// A list row's right-click menu: choose it, tag it, favourite it, archive it, trash or
    /// restore it. The tags go on (or off) all the chosen items when it is one of them.
    pub(super) fn row_menu(&self, id: ItemId, element: gpui::Stateful<gpui::Div>, cx: &Context<Self>) -> AnyElement {
        let Some(overview) = self.vault.as_ref().and_then(|vault| vault.entry(id)).map(|entry| &entry.overview) else {
            return element.into_any_element();
        };
        let (favorite, archived, trashed) = (overview.favorite, overview.archived(), overview.trashed);
        let has_tags = self.menu_has_tags(&[id]);
        let view = cx.weak_entity();
        element
            .context_menu(move |menu, _, _| {
                let action = |what: RowMenu| {
                    let view = view.clone();
                    move |_: &ClickEvent, window: &mut Window, cx: &mut gpui::App| {
                        let _ = view.update(cx, |this, cx| match what {
                            RowMenu::Select => this.start_choosing(&[id], cx),
                            RowMenu::Tag(add) => {
                                let ids = this.menu_targets(&[id], cx);
                                this.ask_bulk_tag(add, ids, window, cx);
                            }
                            RowMenu::Favorite => this.toggle_favorite(id, cx),
                            RowMenu::Archive(on) => this.set_archived(id, on, cx),
                            RowMenu::Trash(on) => this.set_trashed(id, on, cx),
                        });
                    }
                };
                if trashed {
                    return menu.item(PopupMenuItem::new(t("Restore")).on_click(action(RowMenu::Trash(false))));
                }
                let menu = menu
                    .item(PopupMenuItem::new(t("Select")).on_click(action(RowMenu::Select)))
                    .separator()
                    .item(PopupMenuItem::new(t("Add tag…")).on_click(action(RowMenu::Tag(true))));
                let menu = if has_tags { menu.item(PopupMenuItem::new(t("Remove tag…")).on_click(action(RowMenu::Tag(false)))) } else { menu };
                menu.separator()
                    .item(PopupMenuItem::new(if favorite { t("Unfavorite") } else { t("Favorite") }).on_click(action(RowMenu::Favorite)))
                    .item(
                        PopupMenuItem::new(if archived { t("Unarchive") } else { t("Move to archive") })
                            .on_click(action(RowMenu::Archive(!archived))),
                    )
                    .item(PopupMenuItem::new(t("Move to trash")).on_click(action(RowMenu::Trash(true))))
            })
            .into_any_element()
    }

    /// A site group's right-click menu: choose its logins, or tag them (or the chosen items, when
    /// the group is among them).
    pub(super) fn rows_menu(&self, ids: Vec<ItemId>, element: gpui::Stateful<gpui::Div>, cx: &Context<Self>) -> AnyElement {
        let has_tags = self.menu_has_tags(&ids);
        let view = cx.weak_entity();
        let ids = Rc::new(ids);
        element
            .context_menu(move |menu, _, _| {
                let action = |what: RowMenu| {
                    let (view, ids) = (view.clone(), ids.clone());
                    move |_: &ClickEvent, window: &mut Window, cx: &mut gpui::App| {
                        let _ = view.update(cx, |this, cx| match what {
                            RowMenu::Tag(add) => {
                                let targets = this.menu_targets(&ids, cx);
                                this.ask_bulk_tag(add, targets, window, cx);
                            }
                            _ => this.start_choosing(&ids, cx),
                        });
                    }
                };
                let menu = menu
                    .item(PopupMenuItem::new(t("Select")).on_click(action(RowMenu::Select)))
                    .separator()
                    .item(PopupMenuItem::new(t("Add tag…")).on_click(action(RowMenu::Tag(true))));
                if has_tags { menu.item(PopupMenuItem::new(t("Remove tag…")).on_click(action(RowMenu::Tag(false)))) } else { menu }
            })
            .into_any_element()
    }

    /// The tag's picker of existing items, while it is showing.
    pub(super) fn item_pick(&self) -> Option<&ItemPick> {
        match &self.organize.ask {
            Some(Ask::PickItems(pick)) => Some(pick),
            _ => None,
        }
    }

    pub(super) fn item_pick_mut(&mut self) -> Option<&mut ItemPick> {
        match &mut self.organize.ask {
            Some(Ask::PickItems(pick)) => Some(pick),
            _ => None,
        }
    }

    /// Opens the picker of existing items for the open tag.
    pub(super) fn open_item_pick(&mut self, pick: ItemPick, cx: &mut Context<Self>) {
        self.organize.add_menu = false;
        self.organize.ask = Some(Ask::PickItems(Box::new(pick)));
        cx.notify();
    }
}

/// A box's state: ticked, a dash (some of a group), or empty.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Check {
    Off,
    Some,
    On,
}

/// A small check box; `fixed` ones (already so) are drawn faint.
pub(super) fn check_box(state: Check, fixed: bool) -> gpui::Div {
    let filled = state != Check::Off;
    div()
        .size(px(16.))
        .flex_shrink_0()
        .rounded(px(4.))
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(if filled { theme::alpha(theme::accent(), 1.) } else { theme::alpha(theme::LINE_STRONG, 1.) })
        .when(filled, |tick| tick.bg(theme::alpha(theme::accent(), 1.)))
        .when(fixed, |tick| tick.opacity(0.45))
        .children(match state {
            Check::On => Some(icon("Check", theme::ON_ACCENT, 11.)),
            Check::Some => Some(icon("Minus", theme::ON_ACCENT, 11.)),
            Check::Off => None,
        })
}

/// A reminder in words, and its colour: amber when soon, red once due.
pub(super) fn renewal_words(renewal: &Renewal) -> (String, u32) {
    match renewal.days_left {
        0 => (t("Renewal due").to_owned(), DANGER),
        late if late < 0 => (tr!("Renewal {days} {days|day|days} overdue", days = -late), DANGER),
        days => (tr!("Renew in {days} {days|day|days}", days), if renewal.soon() { WARN } else { DIM }),
    }
}

/// A tag shown on its own, in a dialog, with its icon.
fn tag_chip(path: String, look: tag_icons::Look) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .h(px(26.))
        .px(px(9.))
        .rounded(px(6.))
        .bg(theme::raised())
        .border_1()
        .border_color(theme::edge())
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .child(look.icon(accent_text(), 12.))
        .child(path)
        .into_any_element()
}

/// One icon of a tag's icon grid, ringed when it is `current` (no icon: the tag glyph; an id from a
/// newer build rings none), and then drawn in the tag's colour `tint` if it has one.
fn tag_icon_cell(id: &'static str, glyph: &'static str, current: Option<&str>, tint: Option<u32>) -> gpui::Stateful<gpui::Div> {
    let on = current.map_or(id == "tag", |current| current == id);
    theme::tabbable(div().id(SharedString::from(format!("tag-icon-{id}"))))
        .size(px(40.))
        .rounded(px(9.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .border_2()
        .border_color(theme::alpha(theme::accent(), if on { 1. } else { 0. }))
        .bg(if on { theme::alpha(theme::accent(), 0.14) } else { theme::raised() })
        .hover(|style| style.bg(theme::hover()))
        .child(icon(glyph, if on { tint.unwrap_or_else(accent_text) } else { DIM }, 18.))
}

/// A tag dialog's row of colours: Default (the usual colour, a struck-through ring) and the
/// palette (`organize::TAG_COLORS`), round, `current` ringed, each named in its tooltip. `pick`
/// runs with the id chosen (`None`: Default).
fn tag_color_row(
    id: &'static str,
    current: Option<&str>,
    cx: &mut Context<VaultView>,
    pick: impl Fn(&mut VaultView, Option<&'static str>, &mut Context<VaultView>) + 'static,
) -> AnyElement {
    let pick = Rc::new(pick);
    let dark = !theme::is_light();
    let choices = std::iter::once(None).chain(organize::TAG_COLORS.iter().map(Some));
    let swatches = choices.map(|color| {
        let value = color.map(|color| color.id);
        let name = color.map_or(t("Default"), |color| color.name());
        let on = value == current;
        let dot = match color {
            Some(color) => div().size(px(18.)).rounded_full().bg(gpui::rgb(color.value(dark))),
            None => div()
                .size(px(18.))
                .rounded_full()
                .border_1()
                .border_color(rgb(theme::LINE_STRONG))
                .flex()
                .items_center()
                .justify_center()
                .child(icon("Minus", MUTE, 14.).with_transformation(gpui::Transformation::rotate(gpui::radians(-std::f32::consts::FRAC_PI_4)))),
        };
        let pick = pick.clone();
        theme::tabbable(div().id(SharedString::from(format!("{id}-{}", value.unwrap_or("default")))))
            .size(px(26.))
            .flex_shrink_0()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .border_2()
            .border_color(if on { theme::ink(0.85) } else { theme::alpha(theme::LINE, 0.) })
            .hover(|style| style.bg(theme::hover()))
            .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(name).build(window, cx))
            .child(dot)
            .on_click(cx.listener(move |this, _, _, cx| pick(this, value, cx)))
    });
    div().id(id).flex().flex_wrap().items_center().gap(px(6.)).children(swatches).into_any_element()
}

/// A dialog's button that removes something, red.
fn danger_button(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    // Built here rather than from `secondary_button`: its hover can't be set twice.
    theme::tabbable(div().id(id))
        .flex_1()
        .h(px(36.))
        .rounded(px(7.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .border_1()
        .border_color(theme::alpha(DANGER, 0.30))
        .bg(theme::alpha(DANGER, 0.16))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(DANGER))
        .hover(|style| style.bg(theme::alpha(DANGER, 0.26)))
        .child(label)
}

/// The tag dialog's lone Cancel while taking a tag off (a chip does the work).
fn cancel_only(cx: &mut Context<VaultView>) -> AnyElement {
    theme::secondary_button("ask-cancel-only")
        .flex_1()
        .h(px(36.))
        .justify_center()
        .child(t("Cancel"))
        .on_click(cx.listener(|this, _, _, cx| this.close_ask(cx)))
        .into_any_element()
}
