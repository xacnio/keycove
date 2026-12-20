//! The list's order: the sort button over the list, and the own order of a tag's list or of
//! Favorites, made by dragging its rows (`keycove_core::listing::{Sort::Custom, move_in_order}`,
//! synced with the vault: `UnlockedVault::list_order`).
//!
//! A row is lifted by pressing it and moving the pointer; it follows the pointer while a line
//! shows where it would land, the list scrolls near its edges, and letting go there keeps the
//! new order as the list's. Esc, or letting go outside the list, puts it back. A plain click
//! never moves the pointer far enough to lift anything, so clicking, Ctrl/Shift clicking and
//! the right-click menu work as before.

use super::{Category, ListLine, VaultView, item_badge};
use crate::theme::{self, DIM, MUTE, TEXT, accent_text, icon, one_line, px, rgb};
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Corner, Div, FontWeight, Interactivity, Pixels, Point, Stateful, StyleRefinement,
    Task, Window, div,
};
use gpui_component::Selectable;
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use keycove_core::ItemId;
use keycove_core::listing::{self, Sort};
use keycove_core::organize;
use keycove_i18n::tr;
use std::collections::HashMap;
use std::time::Duration;

/// A list row's height and the 1 px under it (`VaultView::list_row`): every row of the long
/// list is this tall, which places the pointer between rows.
const ROW_PITCH: f32 = 55.;

/// How near the list's top or bottom edge the pointer starts scrolling it, and how fast it
/// scrolls at most (per frame).
const SCROLL_ZONE: f32 = 48.;
const SCROLL_STEP: f32 = 14.;

/// How far in from the row's sides the lifted row is drawn.
const LIFT_INSET: f32 = 14.;

#[derive(Default)]
pub(super) struct State {
    /// The order each list that can have its own (a tag's, Favorites) was put in this session,
    /// by `sort_key`. A list not in it opens in its own order when it has one.
    list_sorts: HashMap<String, Sort>,
    /// The rows being dragged, while they are.
    drag: Option<Drag>,
    /// Scrolls the list while the pointer is near its edges during a drag.
    scroller: Option<Task<()>>,
}

impl State {
    /// Ends a drag: drops what it knew and stops the scrolling.
    fn end(&mut self) -> Option<Drag> {
        self.scroller = None;
        self.drag.take()
    }
}

/// A drag of list rows under way.
struct Drag {
    /// What moves: the dragged row's items, or every chosen item when the row is one of them.
    moving: Vec<ItemId>,
    /// The list's items in their order on screen when the drag started (a site's logins
    /// together), what the move is worked out on.
    shown: Vec<ItemId>,
    /// For each gap between rows (before the first row … after the last), where it falls in
    /// `shown`.
    gaps: Vec<usize>,
    /// The gap the rows would land in, if they were let go now; `None` off the list, or where
    /// they would land where they are.
    gap: Option<usize>,
    /// Where the pointer is, in the window.
    pointer: Point<Pixels>,
}

/// What a list row carries while it is dragged: the items it stands for.
#[derive(Clone)]
pub(super) struct RowDrag {
    ids: Vec<ItemId>,
}

/// The lifted row under the pointer: its picture, its name, and how many items move with it.
#[derive(Default)]
pub(super) struct Lifted {
    overview: Option<keycove_core::Overview>,
    title: String,
    line: String,
    /// Shown when more rows than the one lifted move with it (the chosen items).
    count: Option<usize>,
    width: Pixels,
}

impl gpui::Render for Lifted {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // Drawn on its own over the window, so it brings its own text style. A little in from the
        // row's edges, so the line where it would land shows on both sides.
        theme::float_pane()
            .ml(px(LIFT_INSET))
            .w((self.width - px(2. * LIFT_INSET)).max(px(160.)))
            .h(px(ROW_PITCH - 1.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(8.))
            .border_color(rgb(accent_text()))
            .font_family("Geist")
            .text_color(rgb(TEXT))
            .opacity(0.94)
            .children(self.overview.as_ref().map(|overview| {
                div().w(px(super::LIST_BADGE)).flex_shrink_0().flex().justify_center().child(item_badge(overview, super::LIST_BADGE))
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(one_line(self.title.clone()).text_size(px(13.5)).font_weight(FontWeight::MEDIUM))
                    .when(!self.line.is_empty(), |text| text.child(one_line(self.line.clone()).text_size(px(11.5)).text_color(rgb(MUTE)))),
            )
            .children(self.count.map(|count| {
                div()
                    .flex_shrink_0()
                    .px(px(7.))
                    .py(px(1.))
                    .rounded(px(10.))
                    .bg(theme::alpha(theme::accent(), 0.9))
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme::ON_ACCENT))
                    .child(count.to_string())
            }))
    }
}

impl VaultView {
    // The sort.

    /// The order the list is in. A tag's list and Favorites keep the one chosen in them this
    /// session, else their own order when they have one; every other list shares one (never the
    /// custom order).
    pub(super) fn list_sort(&self) -> Sort {
        if let Some(list) = self.orderable_list() {
            if let Some(sort) = self.reorder.list_sorts.get(&sort_key(&list)) {
                return *sort;
            }
            if self.vault.as_ref().is_some_and(|vault| vault.list_order(&list).is_some()) {
                return Sort::Custom;
            }
        }
        if self.sort == Sort::Custom { Sort::Used } else { self.sort }
    }

    /// The list showing when it can have its own order (`listing::Category::orderable`): an open
    /// tag's, or Favorites.
    fn orderable_list(&self) -> Option<listing::Category> {
        if self.category == Category::Tag && self.organize.tag.is_none() {
            return None;
        }
        Some(self.list_category(self.category)).filter(listing::Category::orderable)
    }

    fn set_list_sort(&mut self, sort: Sort, cx: &mut Context<Self>) {
        match self.orderable_list() {
            Some(list) => {
                self.reorder.list_sorts.insert(sort_key(&list), sort);
            }
            None => self.sort = sort,
        }
        cx.notify();
    }

    /// "⇅ Recently used ▾" over the list: a menu of the orders, the current one ticked. A tag's
    /// list and Favorites also offer their own order.
    pub(super) fn sort_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = self.list_sort();
        let orderable = self.orderable_list().is_some();
        let view = cx.weak_entity();
        let button = theme::tabbable(div().id("list-sort"))
            .max_w_full()
            .h(px(24.))
            .pl(px(7.))
            .pr(px(6.))
            .flex()
            .items_center()
            .gap(px(5.))
            .rounded(px(6.))
            .cursor_pointer()
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(DIM))
            .hover(|style| style.bg(theme::hover()).text_color(rgb(TEXT)))
            .child(icon("Sort", MUTE, 12.))
            .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(current.label()))
            .child(icon("ChevronDown", MUTE, 10.));
        SortButton { button, open: false }
            .dropdown_menu_with_anchor(Corner::TopRight, move |menu, _, _| {
                let pick = |sort: Sort| {
                    let view = view.clone();
                    PopupMenuItem::new(sort.label()).checked(sort == current).on_click(move |_, _, cx| {
                        let _ = view.update(cx, |this, cx| this.set_list_sort(sort, cx));
                    })
                };
                let menu = Sort::ALL.into_iter().fold(menu, |menu, sort| menu.item(pick(sort)));
                if orderable { menu.separator().item(pick(Sort::Custom)) } else { menu }
            })
            .into_any_element()
    }

    // Dragging rows.

    /// Whether the list's rows can be dragged into the list's own order: only a tag's list or
    /// Favorites, and not while a search narrows it.
    pub(super) fn can_reorder(&self, cx: &Context<Self>) -> bool {
        self.orderable_list().is_some() && self.query(cx).is_empty()
    }

    /// A list row standing for `ids`, made draggable in a tag's list or Favorites, and faded while it is being
    /// dragged (its place still shows where it came from).
    pub(super) fn draggable_row(&self, row: Stateful<Div>, ids: Vec<ItemId>, cx: &Context<Self>) -> Stateful<Div> {
        let lifted = self.reorder.drag.as_ref().is_some_and(|drag| ids.iter().all(|id| drag.moving.contains(id)));
        let row = row.when(lifted, |row| row.opacity(0.35));
        if !self.can_reorder(cx) {
            return row;
        }
        let view = cx.weak_entity();
        row.on_drag(RowDrag { ids }, move |drag: &RowDrag, _, window, cx| {
            let pointer = window.mouse_position();
            let lifted = view.update(cx, |this, cx| this.start_reorder(&drag.ids, pointer, cx)).unwrap_or_default();
            cx.new(|_| lifted)
        })
    }

    /// The line between rows where the dragged ones would land, on the row at `index`: over it,
    /// or under the last row.
    pub(super) fn drop_mark(&self, index: usize) -> Option<AnyElement> {
        let drag = self.reorder.drag.as_ref()?;
        let gap = drag.gap?;
        let last = drag.gaps.len().checked_sub(2)?;
        let top = if gap == index {
            true
        } else if gap == index + 1 && index == last {
            false
        } else {
            return None;
        };
        let line = div()
            .absolute()
            .left(px(2.))
            .right(px(2.))
            .h(px(2.))
            .rounded(px(1.))
            .bg(rgb(accent_text()))
            .child(div().absolute().left(px(-2.)).top(px(-2.)).size(px(6.)).rounded_full().bg(rgb(accent_text())));
        Some(if top { line.top(px(if index == 0 { 1. } else { -1.5 })) } else { line.bottom(px(0.)) }.into_any_element())
    }

    /// A row was lifted: what moves with it (the chosen items when it is one of them), and the
    /// row drawn under the pointer.
    fn start_reorder(&mut self, ids: &[ItemId], pointer: Point<Pixels>, cx: &mut Context<Self>) -> Lifted {
        let moving = if self.marking() && ids.iter().any(|id| self.organize.marked.contains(id)) {
            self.marked_shown(cx)
        } else {
            ids.to_vec()
        };
        let lines = self.list_lines(&self.visible(cx), cx);
        let (shown, gaps) = shown_and_gaps(&lines);
        self.reorder.drag = Some(Drag { moving: moving.clone(), shown, gaps, gap: None, pointer });
        let view = cx.entity().downgrade();
        self.reorder.scroller = Some(cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                if !view.update(cx, |this, cx| this.auto_scroll(cx)).unwrap_or(false) {
                    break;
                }
            }
        }));
        cx.notify();
        // The lifted row as it looks in the list.
        let vault = self.vault();
        let overview = ids.first().and_then(|id| vault.entry(*id)).map(|entry| entry.overview.clone());
        let (title, line) = match (ids, overview.as_ref()) {
            ([_], Some(overview)) => {
                let line = if overview.subtitle.is_empty() { overview.urls.first().cloned().unwrap_or_default() } else { overview.subtitle.clone() };
                (overview.title.clone(), line)
            }
            (_, Some(overview)) => {
                // As the group's row says it (`VaultView::site_row`).
                let site = keycove_core::site_of(overview).unwrap_or_default();
                let (name, count) = (self.site_name(&site, ids), tr!("{count} {count|account|accounts}", count = ids.len()));
                let line = if name == site { count } else { format!("{site} · {count}") };
                (name, line)
            }
            _ => (String::new(), String::new()),
        };
        let width = self.list_scroll.0.borrow().base_handle.bounds().size.width - px(16.);
        Lifted { overview, title, line, count: (moving.len() > ids.len()).then_some(moving.len()), width }
    }

    /// The pointer moved during a drag of rows (anywhere in the window).
    pub(super) fn drag_moved(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(drag) = self.reorder.drag.as_mut() {
            drag.pointer = pointer;
        }
        self.aim(cx);
    }

    /// Works out the gap under the pointer again (it moved, or the list scrolled under it).
    fn aim(&mut self, cx: &mut Context<Self>) {
        let bounds = self.list_scroll.0.borrow().base_handle.bounds();
        let offset = self.list_scroll.0.borrow().base_handle.offset().y;
        let Some(drag) = self.reorder.drag.as_mut() else { return };
        let rows = drag.gaps.len().saturating_sub(1);
        let gap = bounds.contains(&drag.pointer).then(|| {
            let at = (drag.pointer.y - bounds.top() - offset) / px(ROW_PITCH);
            (at.round().max(0.) as usize).min(rows)
        });
        // No line where letting go would change nothing.
        let gap = gap.filter(|gap| listing::move_in_order(&drag.shown, &drag.moving, drag.gaps[*gap]) != drag.shown);
        if gap != drag.gap {
            drag.gap = gap;
            cx.notify();
        }
    }

    /// One step of scrolling the list while the pointer is near its top or bottom during a drag.
    /// `false` once the drag is over.
    fn auto_scroll(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.reorder.drag.as_ref() else { return false };
        if !cx.has_active_drag() {
            return false;
        }
        let (bounds, offset, rows) = {
            let state = self.list_scroll.0.borrow();
            (state.base_handle.bounds(), state.base_handle.offset(), drag.gaps.len().saturating_sub(1))
        };
        let (y, zone) = (f32::from(drag.pointer.y), SCROLL_ZONE.min(f32::from(bounds.size.height) / 3.));
        let (top, bottom) = (f32::from(bounds.top()), f32::from(bounds.bottom()));
        let speed = if y < top + zone {
            -((top + zone - y) / zone).min(1.)
        } else if y > bottom - zone {
            ((y - (bottom - zone)) / zone).min(1.)
        } else {
            0.
        };
        if speed == 0. {
            return true;
        }
        // The rows and the space under them (`render_list`), less what shows.
        let most = (rows as f32 * ROW_PITCH + 8. - f32::from(bounds.size.height)).max(0.);
        let to = (f32::from(offset.y) - speed * SCROLL_STEP).clamp(-most, 0.);
        if to != f32::from(offset.y) {
            self.list_scroll.0.borrow().base_handle.set_offset(gpui::point(offset.x, px(to)));
            self.aim(cx);
            cx.notify();
        }
        true
    }

    /// The rows were let go over the list: the tag or Favorites keeps the new order (from the
    /// order on screen when another sort was showing), and shows it.
    pub(super) fn drop_rows(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.reorder.end() else { return };
        cx.notify();
        let (Some(gap), Some(list)) = (drag.gap, self.orderable_list()) else { return };
        if !self.can_reorder(cx) {
            return;
        }
        // Worked out on the list as it is now; if it changed under the drag (a sync), nothing moves.
        let (shown, gaps) = shown_and_gaps(&self.list_lines(&self.visible(cx), cx));
        if shown != drag.shown {
            return;
        }
        let order = listing::move_in_order(&shown, &drag.moving, gaps[gap]);
        if order == shown {
            return;
        }
        let Some(vault) = self.vault.as_mut() else { return };
        match vault.set_list_order(&list, &order) {
            Ok(_) => {
                self.reorder.list_sorts.insert(sort_key(&list), Sort::Custom);
            }
            Err(error) => self.notify_toast(tr!("Couldn’t save: {error}", error), cx),
        }
    }

    /// Esc during a drag puts the rows back. `true` when there was one.
    pub(super) fn cancel_reorder(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.reorder.end().is_none() {
            return false;
        }
        cx.stop_active_drag(window);
        cx.notify();
        true
    }

    /// Forgets a drag that ended without a drop (let go outside the list).
    pub(super) fn settle_reorder(&mut self, cx: &Context<Self>) {
        if self.reorder.drag.is_some() && !cx.has_active_drag() {
            self.reorder.end();
        }
    }

    /// Development: a tag's list with more items to order, site groups among them
    /// (`organize-order`), already in its own order (`organize-order-custom`), or long enough to
    /// scroll (`organize-order-long`: everything); Favorites with those items
    /// (`organize-order-fav`).
    #[cfg(debug_assertions)]
    pub(super) fn demo_order(&mut self, page: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.demo_organize("organize-groups", window, cx);
        let more = ["GitHub", "Google", "AWS Console", "Prod web sunucusu", "Müşteri veritabanı", "Sublime Text", "Apple ID"];
        if page == "organize-order-fav" {
            let ids: Vec<ItemId> = self.vault().entries().iter().filter(|entry| more.contains(&entry.overview.title.as_str())).map(|entry| entry.id).collect();
            if let Some(vault) = self.vault.as_mut() {
                for id in ids {
                    let _ = vault.edit_overview(id, |overview| overview.favorite = true);
                }
            }
            self.set_category(Category::Favorites, cx);
            return;
        }
        let long = page == "organize-order-long";
        if long {
            // Every login on its own row, for a list taller than the window.
            self.settings.group_sites = false;
        }
        let ids: Vec<ItemId> = self
            .vault()
            .entries()
            .iter()
            .filter(|entry| long || more.contains(&entry.overview.title.as_str()))
            .map(|entry| entry.id)
            .collect();
        if let Some(vault) = self.vault.as_mut() {
            for id in ids {
                let _ = vault.edit_overview(id, |overview| {
                    if !overview.tags.iter().any(|tag| tag == "Work") {
                        overview.tags.push("Work".into());
                    }
                });
            }
        }
        self.open_tag("Work".into(), cx);
        if page == "organize-order-custom" {
            let mut order = self.visible(cx);
            order.reverse();
            if let Some(vault) = self.vault.as_mut() {
                let _ = vault.set_tag_order("Work", &order);
            }
            self.select_first_visible(cx);
        }
    }
}

/// What `State::list_sorts` keeps a list's sort under: its key, a tag's path as compared
/// (`organize::tag_key`).
fn sort_key(list: &listing::Category) -> String {
    match list {
        listing::Category::Tag(tag) => format!("tag:{}", organize::tag_key(tag)),
        other => other.key(),
    }
}

/// The items of `lines` in their order on screen (a site's logins where its row is), and for each
/// gap between the lines (`lines.len() + 1` of them) where it falls among those items.
fn shown_and_gaps(lines: &[ListLine]) -> (Vec<ItemId>, Vec<usize>) {
    let mut shown: Vec<ItemId> = Vec::new();
    let mut gaps = Vec::with_capacity(lines.len() + 1);
    for line in lines {
        match line {
            ListLine::Item(id) => {
                gaps.push(shown.len());
                shown.push(*id);
            }
            ListLine::Site { ids, .. } => {
                gaps.push(shown.len());
                shown.extend(ids.iter().copied());
            }
            // An open group's logins were counted with its row.
            ListLine::Member(id) => gaps.push(shown.iter().position(|shown| shown == id).unwrap_or(shown.len())),
        }
    }
    gaps.push(shown.len());
    (shown, gaps)
}

/// The sort button, as gpui-component's dropdown menu wants its trigger: it lights while the
/// menu is open.
struct SortButton {
    button: Stateful<Div>,
    open: bool,
}

impl Styled for SortButton {
    fn style(&mut self) -> &mut StyleRefinement {
        self.button.style()
    }
}

impl InteractiveElement for SortButton {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.button.interactivity()
    }
}

impl Selectable for SortButton {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl IntoElement for SortButton {
    type Element = Stateful<Div>;

    fn into_element(self) -> Self::Element {
        self.button.when(self.open, |button| button.bg(theme::hover()).text_color(rgb(TEXT)))
    }
}

impl DropdownMenu for SortButton {}
