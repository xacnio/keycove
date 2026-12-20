//! Putting existing items into a tag: the open tag's picker, every item the lists show with a
//! site's logins under one row (as the item list groups them), chosen with boxes.

use super::organizing::{Check, check_box};
use super::{SITE_INDENT, VaultView, item_badge};
use crate::theme::{self, DIM, MUTE, accent_text, one_line, primary_button, px, rgb};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Subscription, Window, div, uniform_list};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::scroll::Scrollbar;
use keycove_core::ItemId;
use keycove_core::listing::{self, CardFilter, Query};
use keycove_i18n::{t, tr};
use std::collections::HashSet;
use std::rc::Rc;

/// The picker's state while it is open.
pub(super) struct ItemPick {
    /// The tag the chosen items get, as its whole path.
    tag: String,
    input: Entity<InputState>,
    pub(super) picked: HashSet<ItemId>,
    /// The site groups opened by hand; while searching, every group with matches starts open
    /// and `folded` holds the ones closed.
    open: HashSet<String>,
    folded: HashSet<String>,
    scroll: gpui::UniformListScrollHandle,
    _subscription: Subscription,
}

/// One line of the picker.
enum PickLine {
    Site { site: String, ids: Vec<ItemId>, open: bool },
    Item { id: ItemId, member: bool },
}

impl ItemPick {
    /// Development: a site's group shown open.
    #[cfg(debug_assertions)]
    pub(super) fn open_site(&mut self, site: String) {
        self.open.insert(site);
    }
}

const PICK_ROW: f32 = 46.;
const PICK_BADGE: f32 = 28.;

impl VaultView {
    /// Opens the picker of existing items for the open tag.
    pub(super) fn ask_pick_items(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tag) = self.organize.tag.clone() else { return };
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search sites, users, notes…")));
        input.update(cx, |input, cx| input.focus(window, cx));
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                if let Some(pick) = this.item_pick_mut() {
                    pick.folded.clear();
                }
                cx.notify();
            }
        });
        let pick = ItemPick {
            tag,
            input,
            picked: HashSet::new(),
            open: HashSet::new(),
            folded: HashSet::new(),
            scroll: gpui::UniformListScrollHandle::new(),
            _subscription: subscription,
        };
        self.open_item_pick(pick, cx);
    }

    /// Whether an item is in the tag's list already (the tag or one under it).
    fn already_tagged(&self, tag: &listing::Category, id: ItemId) -> bool {
        self.vault().entry(id).is_some_and(|entry| tag.takes(&entry.overview))
    }

    /// The picker's lines: what the lists show (not the trash, the archive or a locked section),
    /// in the list's order, matching the search, a site's logins under its row.
    fn pick_lines(&self, pick: &ItemPick, cx: &Context<Self>) -> Vec<PickLine> {
        let vault = self.vault();
        let typed = pick.input.read(cx).value().trim().to_lowercase();
        let ids = listing::list(vault.entries(), &listing::Category::All, &Query::parse(&typed), self.sort, CardFilter::All);
        let groups = self.settings.group_sites;
        let site = |id: &ItemId| if groups { vault.entry(*id).and_then(|entry| keycove_core::site_of(&entry.overview)) } else { None };
        let mut lines = Vec::with_capacity(ids.len());
        for row in keycove_core::group_by_site(ids, site) {
            match row {
                keycove_core::SiteRow::One(id) => lines.push(PickLine::Item { id, member: false }),
                keycove_core::SiteRow::Site { site, members } => {
                    let open = if typed.is_empty() { pick.open.contains(&site) } else { !pick.folded.contains(&site) };
                    let shown = if open { members.clone() } else { Vec::new() };
                    lines.push(PickLine::Site { site, ids: members, open });
                    lines.extend(shown.into_iter().map(|id| PickLine::Item { id, member: true }));
                }
            }
        }
        lines
    }

    /// The picker's body: the tag, the search, the items, and its buttons.
    pub(super) fn render_item_pick(&self, pick: &ItemPick, cx: &mut Context<Self>) -> AnyElement {
        let lines = Rc::new(self.pick_lines(pick, cx));
        let count = pick.picked.len();
        let view = cx.entity();
        let rows = lines.clone();
        let list = uniform_list("item-pick-rows", lines.len(), move |range, _, cx| {
            view.update(cx, |this, cx| range.filter_map(|index| this.pick_row(&rows[index], cx)).collect::<Vec<_>>())
        })
        .track_scroll(pick.scroll.clone())
        .size_full();
        let empty = lines.is_empty();
        let tag = pick.tag.clone();
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .h(px(24.))
                            .px(px(9.))
                            .rounded(px(6.))
                            .bg(theme::raised())
                            .border_1()
                            .border_color(theme::edge())
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.tag_looks().of(&tag).icon(accent_text(), 11.))
                            .child(tag),
                    ),
            )
            .child(Input::new(&pick.input).h(px(34.)).text_size(px(12.5)).prefix(theme::icon("Search", MUTE, 13.)))
            .child(
                theme::well()
                    .relative()
                    .h(px(330.))
                    .py(px(4.))
                    .px(px(4.))
                    .when(empty, |well| {
                        well.flex().items_center().justify_center().child(div().text_size(px(12.5)).text_color(rgb(MUTE)).child(t("No results")))
                    })
                    .when(!empty, |well| {
                        well.child(list)
                            .child(div().absolute().top_0().left_0().right_0().bottom_0().child(Scrollbar::vertical(&pick.scroll)))
                    }),
            )
            .child(
                div()
                    .mt(px(6.))
                    .w_full()
                    .flex()
                    .gap(px(8.))
                    .child(
                        theme::secondary_button("pick-cancel")
                            .flex_1()
                            .h(px(36.))
                            .justify_center()
                            .child(t("Cancel"))
                            .on_click(cx.listener(|this, _, _, cx| this.close_ask(cx))),
                    )
                    .child(
                        primary_button("pick-add", tr!("Add to tag ({count})", count))
                            .flex_1()
                            .when(count == 0, |button| button.opacity(0.5))
                            .on_click(cx.listener(|this, _, _, cx| this.answer_ask(cx))),
                    ),
            )
            .into_any_element()
    }

    /// One line of the picker: a site's row (its box chooses all its logins, a click opens it),
    /// or an item (a click chooses it; one already in the tag stays ticked).
    fn pick_row(&self, line: &PickLine, cx: &Context<Self>) -> Option<AnyElement> {
        let pick = self.item_pick()?;
        let tag = listing::Category::Tag(pick.tag.clone());
        let vault = self.vault();
        let text = |title: String, line: String| {
            div()
                .flex_1()
                .min_w_0()
                .child(one_line(title).text_size(px(13.)).font_weight(FontWeight::MEDIUM))
                .when(!line.is_empty(), |text| text.child(one_line(line).text_size(px(11.)).text_color(rgb(MUTE))))
        };
        Some(match line {
            PickLine::Item { id, member } => {
                let id = *id;
                let overview = &vault.entry(id)?.overview;
                let already = self.already_tagged(&tag, id);
                let state = if already || pick.picked.contains(&id) { Check::On } else { Check::Off };
                let subtitle = if already {
                    t("Already tagged").to_owned()
                } else if overview.subtitle.is_empty() {
                    overview.urls.first().cloned().unwrap_or_default()
                } else {
                    overview.subtitle.clone()
                };
                let inner = theme::tabbable(div().id(SharedString::from(format!("pick-{id}"))))
                    .size_full()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .pl(px(if *member { 8. + SITE_INDENT } else { 8. }))
                    .pr(px(10.))
                    .rounded(px(7.))
                    .when(!already, |row| row.cursor_pointer().hover(|style| style.bg(theme::hover())))
                    .when(already, |row| row.opacity(0.7))
                    .child(check_box(state, already))
                    .child(item_badge(overview, PICK_BADGE))
                    .child(text(overview.title.clone(), subtitle))
                    .when(!already, |row| row.on_click(cx.listener(move |this, _, _, cx| this.toggle_picked(vec![id], cx))));
                div().h(px(PICK_ROW)).w_full().child(inner).into_any_element()
            }
            PickLine::Site { site, ids, open } => {
                let first = &vault.entry(*ids.first()?)?.overview;
                let free: Vec<ItemId> = ids.iter().copied().filter(|id| !self.already_tagged(&tag, *id)).collect();
                let ticked = ids.len() - free.len() + free.iter().filter(|id| pick.picked.contains(id)).count();
                let state = if ticked == 0 {
                    Check::Off
                } else if ticked == ids.len() {
                    Check::On
                } else {
                    Check::Some
                };
                let fixed = free.is_empty();
                let name = self.site_name(site, ids);
                let count = tr!("{count} {count|account|accounts}", count = ids.len());
                let line = if name == *site { count } else { format!("{site} · {count}") };
                let (fold, open) = (site.clone(), *open);
                let check = theme::tabbable(div().id(SharedString::from(format!("pick-site-box-{site}"))))
                    .flex_shrink_0()
                    .p(px(3.))
                    .m(px(-3.))
                    .child(check_box(state, fixed))
                    .when(!fixed, |check| {
                        check.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_picked(free.clone(), cx);
                        }))
                    });
                div()
                    .h(px(PICK_ROW))
                    .w_full()
                    .child(
                        theme::tabbable(div().id(SharedString::from(format!("pick-site-{site}"))))
                            .size_full()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .pl(px(8.))
                            .pr(px(10.))
                            .rounded(px(7.))
                            .cursor_pointer()
                            .hover(|style| style.bg(theme::hover()))
                            .child(check)
                            .child(item_badge(first, PICK_BADGE))
                            .child(text(name, line))
                            .child(theme::icon(if open { "ChevronDown" } else { "ChevronRight" }, DIM, 13.))
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_pick_site(&fold, cx))),
                    )
                    .into_any_element()
            }
        })
    }

    /// Chooses `ids` in the picker, or lets them go when all already are.
    fn toggle_picked(&mut self, ids: Vec<ItemId>, cx: &mut Context<Self>) {
        if let Some(pick) = self.item_pick_mut() {
            if ids.iter().all(|id| pick.picked.contains(id)) {
                for id in &ids {
                    pick.picked.remove(id);
                }
            } else {
                pick.picked.extend(ids);
            }
        }
        cx.notify();
    }

    /// Opens or closes a site's group in the picker.
    fn toggle_pick_site(&mut self, site: &str, cx: &mut Context<Self>) {
        let searching = self.item_pick().is_some_and(|pick| !pick.input.read(cx).value().trim().is_empty());
        if let Some(pick) = self.item_pick_mut() {
            let set = if searching { &mut pick.folded } else { &mut pick.open };
            if !set.remove(site) {
                set.insert(site.to_owned());
            }
        }
        cx.notify();
    }

    /// The picker's Add: the tag goes on the chosen items (the shared `organize::add_tag`, synced
    /// like any edit).
    pub(super) fn add_picked(&mut self, pick: &ItemPick, cx: &mut Context<Self>) {
        let ids: Vec<ItemId> = pick.picked.iter().copied().collect();
        let Some(vault) = self.vault.as_mut() else { return };
        match keycove_core::organize::add_tag(vault, &ids, &pick.tag) {
            Ok(added) => self.notify_toast(tr!("Added to {count} {count|item|items}", count = added), cx),
            Err(error) => self.notify_toast(tr!("Couldn’t save: {error}", error), cx),
        }
    }
}
