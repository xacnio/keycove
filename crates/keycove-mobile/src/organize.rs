//! Tags as a tree, the archive, renewal reminders and changes to many items at once
//! (`keycove_core::organize`), for the phones.

use crate::{KeycoveError, Result, item_of, parse_id, with_vault, Item};
use keycove_core::organize::{self, Bulk, Renewal};
use keycove_core::ItemId;
use keycove_core::listing::Category;

/// One tag in the tree the lists show (`Work/Servers` under `Work`).
#[derive(Debug, Clone, uniffi::Record)]
pub struct TagNode {
    /// The whole path, `Work/Servers`: what [`items_with_tag`] and the lists filter by.
    pub path: String,
    /// Its last level, `Servers`: what the tree shows.
    pub name: String,
    /// 0 at the top.
    pub depth: u32,
    /// Items with this tag or one under it.
    pub count: u32,
    pub has_children: bool,
    /// The icon chosen for this exact path ([`tag_icon_ids`], or an id a newer build knows: show
    /// the default tag glyph for an id the app doesn't know); `None`: the default glyph.
    pub icon: Option<String>,
    /// The colour chosen for this exact path's icon: an id of [`tag_colors`] (draw its `dark` or
    /// `light` shade by the theme); `None`: the icon's usual colour.
    pub color: Option<String>,
}

impl From<organize::TagNode> for TagNode {
    fn from(node: organize::TagNode) -> Self {
        TagNode {
            path: node.path,
            name: node.name,
            depth: node.depth,
            count: node.count,
            has_children: node.has_children,
            icon: node.icon,
            color: node.color,
        }
    }
}

impl From<&TagNode> for organize::TagNode {
    fn from(node: &TagNode) -> Self {
        organize::TagNode {
            path: node.path.clone(),
            name: node.name.clone(),
            depth: node.depth,
            count: node.count,
            has_children: node.has_children,
            icon: node.icon.clone(),
            color: node.color.clone(),
        }
    }
}

/// A colour a tag's icon can have, with its shade for each theme.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TagColor {
    /// What [`set_tag_color`] takes and [`TagNode::color`] carries: `red`, `blue`…
    pub id: String,
    /// Its name in the language given to [`crate::start`]: for the picker's tooltips and screen
    /// readers.
    pub name: String,
    /// The shade on dark backgrounds, `0xRRGGBB` (no alpha): a light tint, at least 5:1 against
    /// the dark theme's background.
    pub dark: u32,
    /// The shade on light backgrounds, `0xRRGGBB` (no alpha): a deep tone, at least 5:1 against
    /// the light theme's background.
    pub light: u32,
}

/// Where an item's renewal reminder stands.
#[derive(Debug, Clone, uniffi::Record)]
pub struct RenewalInfo {
    pub every_days: u32,
    /// When it was last renewed, ms since the epoch.
    pub renewed_at: i64,
    /// When it is due, ms since the epoch.
    pub due_at: i64,
    /// Days until due; 0 or less once due (days late, negated).
    pub days_left: i64,
    /// `due`, `soon` (within a week) or `later`.
    pub state: String,
}

impl From<Renewal> for RenewalInfo {
    fn from(renewal: Renewal) -> Self {
        RenewalInfo {
            every_days: renewal.every_days,
            renewed_at: renewal.renewed_at,
            due_at: renewal.due_at,
            days_left: renewal.days_left,
            state: if renewal.due() {
                "due"
            } else if renewal.soon() {
                "soon"
            } else {
                "later"
            }
            .to_owned(),
        }
    }
}

/// An item with a reminder and where it stands.
#[derive(Debug, Clone, uniffi::Record)]
pub struct RenewalItem {
    pub item: Item,
    pub renewal: RenewalInfo,
}

/// The intervals the editor offers for renewal reminders, in days.
#[uniffi::export]
pub fn renewal_choices() -> Vec<u32> {
    organize::RENEWAL_CHOICES.to_vec()
}

/// Every tag in use (outside the trash and the archive) and every tag made with [`create_tag`]
/// (count 0 when no items carry it), with the levels above them, depth first, each with its icon.
#[uniffi::export]
pub fn tag_tree() -> Result<Vec<TagNode>> {
    with_vault(|vault| Ok(organize::vault_tag_tree(vault).into_iter().map(TagNode::from).collect()))
}

/// The icons a tag can have, in the order the picker shows them (`tag`, the default glyph, first).
#[uniffi::export]
pub fn tag_icon_ids() -> Vec<String> {
    organize::TAG_ICONS.iter().map(|id| (*id).to_owned()).collect()
}

/// Sets the icon of the tag `path` (any case); `None` (or empty) takes it back to the default.
/// Only that path's: the tags under it keep theirs. Kept in the vault and synced (call the sync
/// soon, as after other edits); renaming or deleting the tag carries it along. Nothing for an id
/// that can't be one (`a-z0-9_-`, at most 32) or past 500 tags with an icon.
#[uniffi::export]
pub fn set_tag_icon(path: String, icon: Option<String>) -> Result<()> {
    with_vault(|vault| {
        vault.set_tag_icon(&path, icon.as_deref())?;
        Ok(())
    })
}

/// The icon of the tag `path` (any case): for a tag shown on its own, such as an item's tag chip.
/// `None`: the default glyph, or the vault is locked. The tree carries them as `TagNode::icon`.
#[uniffi::export]
pub fn tag_icon(path: String) -> Option<String> {
    with_vault(|vault| Ok(vault.tag_icon(&path))).ok().flatten()
}

/// The colours a tag's icon can have, in the order the picker shows them (offer "none" besides
/// them: the icon's usual colour). The same palette on every app.
#[uniffi::export]
pub fn tag_colors() -> Vec<TagColor> {
    organize::TAG_COLORS
        .iter()
        .map(|color| TagColor { id: color.id.to_owned(), name: color.name().to_owned(), dark: color.dark, light: color.light })
        .collect()
}

/// Sets the colour of the tag `path`'s icon (any case): an id of [`tag_colors`]; `None` (or
/// empty) takes it back to the icon's usual colour. Only that path's: the tags under it keep
/// theirs. Kept in the vault and synced (call the sync soon, as after other edits); renaming or
/// deleting the tag carries it along. Nothing for an id not in [`tag_colors`] or past 500 tags with
/// a colour.
#[uniffi::export]
pub fn set_tag_color(path: String, color: Option<String>) -> Result<()> {
    with_vault(|vault| {
        vault.set_tag_color(&path, color.as_deref())?;
        Ok(())
    })
}

/// The colour of the tag `path`'s icon (any case), an id of [`tag_colors`]: for a tag shown on
/// its own, such as an item's tag chip. `None`: the icon's usual colour, or the vault is locked.
/// The tree carries them as `TagNode::color`.
#[uniffi::export]
pub fn tag_color(path: String) -> Option<String> {
    with_vault(|vault| Ok(vault.tag_color(&path))).ok().flatten()
}

/// The custom order of the tag `tag`'s items (any case; synced): item ids, first shown first,
/// only those still in the tag. `None`: the tag has none (open it in the sort chosen before), or
/// the vault is locked. When it has one, open the tag's list in "Custom order" (`ListFilter::sort`
/// `custom`: [`crate::list_items`] applies it). The tags under it have their own.
#[uniffi::export]
pub fn tag_order(tag: String) -> Option<Vec<String>> {
    with_vault(|vault| Ok(vault.tag_order(&tag))).ok().flatten().map(|ids| ids.iter().map(ItemId::to_string).collect())
}

/// Keeps `ids` as the custom order of the tag `tag` (any case): after a drag, the result of
/// [`move_in_order`]. Kept in the vault and synced (call the sync soon, as after other edits);
/// renaming the tag carries it along, deleting it drops it. Ids not in the tag (or not ids) are
/// left out; none left takes the order away. Nothing past 500 tags with an order.
#[uniffi::export]
pub fn set_tag_order(tag: String, ids: Vec<String>) -> Result<()> {
    let ids: Vec<ItemId> = ids.iter().filter_map(|id| parse_id(id).ok()).collect();
    with_vault(|vault| {
        vault.set_tag_order(&tag, &ids)?;
        Ok(())
    })
}

/// Whether the list `category` (a [`crate::ListFilter::category`] key) can be put in the person's
/// own order: `fav` (`favorites`) and `tag:<path>`. Only those lists offer "Custom order" in their
/// sort menu and let their rows be dragged.
#[uniffi::export]
pub fn list_orderable(category: String) -> bool {
    Category::from_key(&category).is_some_and(|category| category.orderable())
}

/// The custom order of the list `category` (a [`crate::ListFilter::category`] key: `fav`,
/// `favorites` or `tag:<path>`; synced): item ids, first shown first, only those still in the list
/// (still favorite, still carrying the tag). `None`: the list has none (open it in the sort chosen
/// before), it can't have one ([`list_orderable`]), or the vault is locked. When it has one, open
/// the list in "Custom order" (`ListFilter::sort` `custom`: [`crate::list_items`] applies it).
/// For a tag, the same as [`tag_order`].
#[uniffi::export]
pub fn list_order(category: String) -> Option<Vec<String>> {
    let category = Category::from_key(&category)?;
    with_vault(|vault| Ok(vault.list_order(&category))).ok().flatten().map(|ids| ids.iter().map(ItemId::to_string).collect())
}

/// Keeps `ids` as the custom order of the list `category` (`fav`, `favorites` or `tag:<path>`):
/// after a drag, the result of [`move_in_order`]. Kept in the vault and synced (call the sync
/// soon, as after other edits). Ids no longer in the list (or not ids) are left out; none left
/// takes the order away. Nothing for a list that can't have one ([`list_orderable`]). For a tag,
/// the same as [`set_tag_order`].
#[uniffi::export]
pub fn set_list_order(category: String, ids: Vec<String>) -> Result<()> {
    let ids: Vec<ItemId> = ids.iter().filter_map(|id| parse_id(id).ok()).collect();
    let category = Category::from_key(&category);
    with_vault(|vault| {
        if let Some(category) = category {
            vault.set_list_order(&category, &ids)?;
        }
        Ok(())
    })
}

/// What a drag in a tag's list or in Favorites saves (`keycove_core::listing::move_in_order`), the
/// same on every app: `visible` (every id of the list in the order on screen, a site group's members where
/// they are listed) with the `moving` ids taken out and put back as one block (in `visible`'s
/// order) at `to_index`. `to_index` is a gap of `visible` BEFORE anything is taken out: 0 before
/// the first id, `i` just before the id now at `i`, `visible.size` after the last; the block lands
/// before the first id at or after it that isn't moving. For a row of several ids (a site's
/// group) the gap before it is the index of its first id. Dragging a group row moves all its
/// members; one login of an open group, only that login; in selection mode, every selected item.
/// Ids of `moving` not in `visible` are ignored. Save the result with [`set_list_order`] (or
/// [`set_tag_order`]); when the list was in another sort, `visible` is that sort's order: the list
/// switches to custom.
#[uniffi::export]
pub fn move_in_order(visible: Vec<String>, moving: Vec<String>, to_index: u32) -> Vec<String> {
    keycove_core::listing::move_in_order(&visible, &moving, to_index as usize)
}

/// Makes the tag `path` on its own, with no items (cleaned; `Parent/Name` for one under another):
/// it shows in [`tag_tree`] and `homeCounts().tags` with count 0 (the levels above it too) and
/// stays until [`delete_tag`], even with no items. `false`, changing nothing, when the name is
/// empty, the tree already shows the tag (any case: show "already exists"), or 500 tags are made
/// already. Kept in the vault and synced (call the sync soon, as after other edits); set an icon
/// with [`set_tag_icon`] after. [`rename_tag`] and [`delete_tag`] work on it like on any tag
/// (returning 0 items when none carry it: it moved or went all the same, so refresh anyway).
#[uniffi::export]
pub fn create_tag(path: String) -> Result<bool> {
    with_vault(|vault| Ok(vault.create_tag(&path)?))
}

/// The tree as shown with some tags folded (`keycove_core::organize::shown_tags`): a node under
/// a folded tag is left out. `folded`: the paths the person folded (any case). Every platform
/// starts open and keeps the FOLDED set.
#[uniffi::export]
pub fn shown_tags(nodes: Vec<TagNode>, folded: Vec<String>) -> Vec<TagNode> {
    let core: Vec<organize::TagNode> = nodes.iter().map(organize::TagNode::from).collect();
    let shown: Vec<&str> = organize::shown_tags(&core, &folded).into_iter().map(|node| node.path.as_str()).collect();
    let mut at = 0;
    nodes
        .into_iter()
        .filter(|node| {
            let keep = shown.get(at).is_some_and(|path| *path == node.path);
            if keep {
                at += 1;
            }
            keep
        })
        .collect()
}

/// Whether any of `tags` is `filter` or lies under it (`Work/Servers` under `Work`): how the
/// lists filter by a tag of the tree.
#[uniffi::export]
pub fn has_tag(tags: Vec<String>, filter: String) -> bool {
    organize::has_tag(&tags, &filter)
}

/// A tag as kept: each level trimmed, empty levels left out.
#[uniffi::export]
pub fn clean_tag(tag: String) -> String {
    organize::clean_tag(&tag)
}

/// Renames a tag and those under it on every item. Returns how many items changed: 0 for a tag
/// only made ([`create_tag`]), which moved all the same. Their icons and custom orders
/// move along (a new path that has one keeps its own). The folded tags follow ([`folded_tags`]: the tag and those under it keep their fold); move the open tag
/// with [`moved_tag_path`].
#[uniffi::export]
pub fn rename_tag(from: String, to: String) -> Result<u32> {
    if organize::clean_tag(&to).is_empty() {
        return Err(KeycoveError::Failed(keycove_i18n::t("Enter a name").into()));
    }
    let changed = with_vault(|vault| Ok(organize::rename_tag(vault, &from, &to)? as u32))?;
    // Only a preference: the rename stands if it can't be kept.
    let _ = edit_folded(|folded| organize::rename_paths(folded, &from, &to));
    Ok(changed)
}

/// Takes a tag and those under it off every item (the items stay), and deletes the made ones
/// ([`create_tag`]). Returns how many items changed: 0 for a tag only made, gone all the same.
/// Their icons, custom orders and folds go too ([`folded_tags`]); leave the open tag when [`moved_tag_path`] says so.
#[uniffi::export]
pub fn delete_tag(tag: String) -> Result<u32> {
    let changed = with_vault(|vault| Ok(organize::delete_tag(vault, &tag)? as u32))?;
    let _ = edit_folded(|folded| organize::drop_paths(folded, &tag));
    Ok(changed)
}

/// Where the open tag `path` is after the tag `from` was renamed to `to`
/// (`keycove_core::organize::moved_path`): it moves along when it is `from` or under it, else
/// stays; `None` when it went (`to` empty, as after [`delete_tag`]): show All then.
#[uniffi::export]
pub fn moved_tag_path(path: String, from: String, to: String) -> Option<String> {
    organize::moved_path(&path, &from, &to)
}

/// The tags of these items, each once in any case, by name: whatever the items' state (chosen in
/// the trash or the archive too), for the bulk "Remove tag" picker
/// (`keycove_core::organize::tags_of_any`). Unknown ids are skipped.
#[uniffi::export]
pub fn tags_of_items(ids: Vec<String>) -> Result<Vec<String>> {
    let ids: Vec<ItemId> = ids.iter().filter_map(|id| parse_id(id).ok()).collect();
    with_vault(|vault| Ok(organize::tags_of_any(ids.iter().filter_map(|id| vault.entry(*id)).map(|entry| &entry.overview))))
}

/// This profile's local prefs file (`keycove_core::local`).
fn local_prefs_path() -> Result<std::path::PathBuf> {
    crate::with_state(|state| Ok(state.dir.join(keycove_core::local::FILE)))
}

/// Changes the folded tags with `edit`, kept sealed in the profile's local prefs.
fn edit_folded(edit: impl FnOnce(&[String]) -> Vec<String>) -> Result<Vec<String>> {
    let path = local_prefs_path()?;
    with_vault(|vault| {
        let prefs = keycove_core::local::LocalPrefs::update(vault, &path, |prefs| prefs.folded_tags = edit(&prefs.folded_tags))?;
        Ok(prefs.folded_tags)
    })
}

/// The tag tree's folded tags (paths, any case; the tree starts open), for [`shown_tags`]. Kept
/// per profile, sealed with the vault key next to the vault (`keycove_core::local`): fails
/// `Locked` while the vault is locked.
#[uniffi::export]
pub fn folded_tags() -> Result<Vec<String>> {
    let path = local_prefs_path()?;
    with_vault(|vault| Ok(keycove_core::local::LocalPrefs::read(vault, &path).folded_tags))
}

/// Keeps `folded` as the folded tags (cleaned, each once, by name); returns them as kept.
#[uniffi::export]
pub fn set_folded_tags(folded: Vec<String>) -> Result<Vec<String>> {
    edit_folded(|_| organize::clean_paths(&folded))
}

/// Folds `path` when it is open, else opens it (`keycove_core::organize::toggle_folded`): a tap
/// on a tag's arrow. Returns the folded tags as kept.
#[uniffi::export]
pub fn toggle_folded_tag(path: String) -> Result<Vec<String>> {
    edit_folded(|folded| organize::toggle_folded(folded, &path))
}

/// Adds the folded tags the app kept itself before (its plain preferences) to those kept here,
/// once: then delete the old preference. Returns the folded tags as kept. Safe to repeat.
#[uniffi::export]
pub fn import_folded_tags(folded: Vec<String>) -> Result<Vec<String>> {
    edit_folded(|kept| organize::clean_paths(&[kept, folded.as_slice()].concat()))
}

fn ids_of(ids: &[String]) -> Result<Vec<ItemId>> {
    ids.iter().map(|id| parse_id(id)).collect()
}

fn bulk(ids: Vec<String>, action: Bulk) -> Result<u32> {
    let ids = ids_of(&ids)?;
    with_vault(|vault| Ok(organize::apply(vault, &ids, &action)? as u32))
}

/// Does `action` to these items and returns how many CHANGED (items already so are left alone,
/// with no new revision): what the "n items …" toast says. `action`: `favorite`, `unfavorite`,
/// `archive`, `unarchive`, `trash`, `restore`, `add_tag`, `remove_tag` (both with `tag`). Pass
/// only the chosen items still shown (a filter may have hidden some since they were chosen).
#[uniffi::export]
pub fn bulk_apply(ids: Vec<String>, action: String, tag: Option<String>) -> Result<u32> {
    let tag = || -> Result<String> {
        tag.clone()
            .map(|tag| organize::clean_tag(&tag))
            .filter(|tag| !tag.is_empty())
            .ok_or_else(|| KeycoveError::Failed(keycove_i18n::t("Enter a name").into()))
    };
    let action = match action.as_str() {
        "favorite" => Bulk::Favorite(true),
        "unfavorite" => Bulk::Favorite(false),
        "archive" => Bulk::Archive(true),
        "unarchive" => Bulk::Archive(false),
        "trash" => Bulk::Trash(true),
        "restore" => Bulk::Trash(false),
        "add_tag" => Bulk::AddTag(tag()?),
        "remove_tag" => Bulk::RemoveTag(tag()?),
        other => return Err(KeycoveError::Failed(format!("unknown action {other}"))),
    };
    bulk(ids, action)
}

/// Adds a tag to these items, for the tests ([`bulk_apply`] `add_tag`).
#[cfg(test)]
pub fn add_tag_to_items(ids: Vec<String>, tag: String) -> Result<u32> {
    bulk(ids, Bulk::AddTag(tag))
}

/// Takes a tag off these items, for the tests ([`bulk_apply`] `remove_tag`).
#[cfg(test)]
pub fn remove_tag_from_items(ids: Vec<String>, tag: String) -> Result<u32> {
    bulk(ids, Bulk::RemoveTag(tag))
}

/// Moves these items to the archive, or back out of it.
#[uniffi::export]
pub fn set_items_archived(ids: Vec<String>, archived: bool) -> Result<u32> {
    bulk(ids, Bulk::Archive(archived))
}

/// Turns an item's renewal reminder on (every `days`) or off (`None`).
#[uniffi::export]
pub fn set_renewal(id: String, days: Option<u32>) -> Result<()> {
    let id = parse_id(&id)?;
    with_vault(|vault| Ok(vault.edit_overview(id, |overview| overview.set_renew_every_days(days))?))
}

/// Marks an item renewed now: its reminder starts over.
#[uniffi::export]
pub fn mark_renewed(id: String) -> Result<()> {
    let id = parse_id(&id)?;
    with_vault(|vault| Ok(organize::mark_renewed(vault, id, keycove_core::now_ms())?))
}

/// Every item with a reminder (outside the trash, the archive and a locked section), soonest due
/// first. Opens the items' secrets (for when their password last changed): off the main thread.
#[uniffi::export]
pub fn renewals() -> Result<Vec<RenewalItem>> {
    with_vault(|vault| {
        let found = organize::renewals(vault, keycove_core::now_ms())?;
        Ok(found
            .into_iter()
            .filter_map(|(id, renewal)| {
                let entry = vault.entry(id).filter(|entry| !entry.locked)?;
                Some(RenewalItem { item: item_of(id, &entry.overview), renewal: renewal.into() })
            })
            .collect())
    })
}

/// One renewal notification to schedule. The texts are generic on purpose (how many, never
/// which item): the OS keeps them and shows them on the lock screen.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RenewalAlert {
    /// When to show it, ms since the epoch (the chosen hour, local time).
    pub at_ms: i64,
    /// Reminders due by then, the late ones included.
    pub due: u32,
    /// Reminders due within a week after it, not yet due.
    pub soon: u32,
    /// "Renewal reminder", in the language given to `start`.
    pub title: String,
    /// "3 items are due for renewal", "1 item is due for renewal within a week"…
    pub body: String,
}

/// The renewal notifications to schedule, replacing every one scheduled before.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RenewalSchedule {
    /// Soonest first, at most 30, all in the future: one at `hour` on each day a reminder falls
    /// due or comes within the week.
    pub alerts: Vec<RenewalAlert>,
    /// Reminders due now: for the app to show (they get no notification of their own, or one
    /// would come at every unlock).
    pub already_due: u32,
}

/// The renewal notifications to schedule now (`keycove_core::organize::renewal_schedule`): call
/// on unlocking and after items change (also by a sync), cancel the ones scheduled before and
/// schedule these. `now_ms`: the clock; `tz_offset_minutes`: the device's offset from UTC now
/// (east positive: Istanbul 180); `hour`: the person's setting (`settings_defaults().renewal_hour`).
/// Leaves out the trash, the archive and the protected section's items. Opens the items' secrets
/// (for when their password last changed): off the main thread.
#[uniffi::export]
pub fn renewal_alerts(now_ms: i64, tz_offset_minutes: i32, hour: u32) -> Result<RenewalSchedule> {
    with_vault(|vault| {
        let schedule = organize::renewal_schedule(vault, now_ms, tz_offset_minutes, hour)?;
        Ok(RenewalSchedule {
            alerts: schedule
                .alerts
                .iter()
                .map(|alert| {
                    let (title, body) = organize::renewal_alert_text(alert);
                    RenewalAlert { at_ms: alert.at_ms, due: alert.due, soon: alert.soon, title, body }
                })
                .collect(),
            already_due: schedule.already_due,
        })
    })
}

/// The items in the archive (not in a locked section), by title.
#[uniffi::export]
pub fn archived_items() -> Result<Vec<Item>> {
    with_vault(|vault| {
        let mut items: Vec<Item> = vault
            .entries()
            .iter()
            .filter(|entry| !entry.locked && !entry.overview.trashed && entry.overview.archived())
            .map(|entry| item_of(entry.id, &entry.overview))
            .collect();
        items.sort_by_key(|item| item.title.to_lowercase());
        Ok(items)
    })
}

// ---- A site's logins put in order ----

impl organize::SiteMember for Item {
    fn title(&self) -> &str {
        &self.title
    }
    fn subtitle(&self) -> &str {
        &self.subtitle
    }
    fn used_at(&self) -> Option<i64> {
        Some(self.used_at)
    }
    fn updated_at(&self) -> i64 {
        self.updated_at
    }
    fn favorite(&self) -> bool {
        self.favorite
    }
}

/// The orders a site's logins can be put in at once, as shown: `name`, `username`, `recent`,
/// `favorites`.
#[uniffi::export]
pub fn site_sorts() -> Vec<String> {
    organize::SiteSort::ALL.iter().map(|sort| sort.key().to_owned()).collect()
}

/// A site's logins (in their current order) put in one of [`site_sorts`]' orders, as the
/// desktop does: by title then username, by username (both folded like the lists), the one
/// used last first (else changed last), or favourites first; ties keep their order. An unknown
/// sort leaves them as they are. Save the result with `set_site_order`.
#[uniffi::export]
pub fn sort_site_items(mut items: Vec<Item>, sort: String) -> Vec<Item> {
    if let Some(sort) = organize::SiteSort::from_key(&sort) {
        organize::sort_site(&mut items, sort);
    }
    items
}
