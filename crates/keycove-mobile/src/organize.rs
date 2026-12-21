// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tag tree, archive, renewal reminders and bulk edits (`keycove_core::organize`).

use crate::{KeycoveError, Result, item_of, parse_id, with_vault, Item};
use keycove_core::organize::{self, Bulk, Renewal};
use keycove_core::ItemId;
use keycove_core::listing::Category;

/// A tag tree node (`Work/Servers` under `Work`).
#[derive(Debug, Clone, uniffi::Record)]
pub struct TagNode {
    /// Full path, used for filtering.
    pub path: String,
    /// Last level, as shown.
    pub name: String,
    /// 0 at the top.
    pub depth: u32,
    /// Items with this tag or one under it.
    pub count: u32,
    pub has_children: bool,
    /// Icon id for this exact path ([`tag_icon_ids`]); `None` or an unknown id: the default glyph.
    pub icon: Option<String>,
    /// Colour id from [`tag_colors`] for this exact path; `None`: the icon's usual colour.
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

/// Tag icon colour with a shade per theme.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TagColor {
    /// `red`, `blue`…
    pub id: String,
    /// Localized, for tooltips and screen readers.
    pub name: String,
    /// `0xRRGGBB` for dark backgrounds, at least 5:1 contrast.
    pub dark: u32,
    /// `0xRRGGBB` for light backgrounds, at least 5:1 contrast.
    pub light: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct RenewalInfo {
    pub every_days: u32,
    /// Ms since epoch.
    pub renewed_at: i64,
    /// Ms since epoch.
    pub due_at: i64,
    /// 0 or less once due (negated days late).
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

#[derive(Debug, Clone, uniffi::Record)]
pub struct RenewalItem {
    pub item: Item,
    pub renewal: RenewalInfo,
}

/// Renewal intervals offered by the editor, in days.
#[uniffi::export]
pub fn renewal_choices() -> Vec<u32> {
    organize::RENEWAL_CHOICES.to_vec()
}

/// Tags in use (outside trash and archive) plus [`create_tag`] tags, with parent levels, depth first.
#[uniffi::export]
pub fn tag_tree() -> Result<Vec<TagNode>> {
    with_vault(|vault| Ok(organize::vault_tag_tree(vault).into_iter().map(TagNode::from).collect()))
}

/// Tag icon ids in picker order, `tag` (the default) first.
#[uniffi::export]
pub fn tag_icon_ids() -> Vec<String> {
    organize::TAG_ICONS.iter().map(|id| (*id).to_owned()).collect()
}

/// Sets the icon of `path` only (any case); `None` or empty resets it. Synced; follows renames.
/// Ignored for invalid ids (`a-z0-9_-`, max 32) or past 500 tags with an icon.
#[uniffi::export]
pub fn set_tag_icon(path: String, icon: Option<String>) -> Result<()> {
    with_vault(|vault| {
        vault.set_tag_icon(&path, icon.as_deref())?;
        Ok(())
    })
}

/// Icon of `path` (any case), for a lone tag chip; `None` for the default or while locked.
#[uniffi::export]
pub fn tag_icon(path: String) -> Option<String> {
    with_vault(|vault| Ok(vault.tag_icon(&path))).ok().flatten()
}

/// Tag colours in picker order (offer "none" too). The same palette on every app.
#[uniffi::export]
pub fn tag_colors() -> Vec<TagColor> {
    organize::TAG_COLORS
        .iter()
        .map(|color| TagColor { id: color.id.to_owned(), name: color.name().to_owned(), dark: color.dark, light: color.light })
        .collect()
}

/// Sets the icon colour of `path` only (any case); `None` or empty resets it. Synced; follows
/// renames. Ignored for unknown ids or past 500 tags with a colour.
#[uniffi::export]
pub fn set_tag_color(path: String, color: Option<String>) -> Result<()> {
    with_vault(|vault| {
        vault.set_tag_color(&path, color.as_deref())?;
        Ok(())
    })
}

/// Icon colour of `path` (any case), for a lone tag chip; `None` for the default or while locked.
#[uniffi::export]
pub fn tag_color(path: String) -> Option<String> {
    with_vault(|vault| Ok(vault.tag_color(&path))).ok().flatten()
}

/// Custom order of the tag's items (synced), only ids still tagged. `None` when unset or locked.
/// When set, open the list with sort `custom`. Subtags have their own.
#[uniffi::export]
pub fn tag_order(tag: String) -> Option<Vec<String>> {
    with_vault(|vault| Ok(vault.tag_order(&tag))).ok().flatten().map(|ids| ids.iter().map(ItemId::to_string).collect())
}

/// Stores the tag's custom order (e.g. from [`move_in_order`]). Synced; follows renames, dropped on
/// delete. Unknown ids are dropped; an empty list clears it. Ignored past 500 ordered tags.
#[uniffi::export]
pub fn set_tag_order(tag: String, ids: Vec<String>) -> Result<()> {
    let ids: Vec<ItemId> = ids.iter().filter_map(|id| parse_id(id).ok()).collect();
    with_vault(|vault| {
        vault.set_tag_order(&tag, &ids)?;
        Ok(())
    })
}

/// Whether `category` supports a custom order: `fav` (`favorites`) and `tag:<path>`.
#[uniffi::export]
pub fn list_orderable(category: String) -> bool {
    Category::from_key(&category).is_some_and(|category| category.orderable())
}

/// Custom order of `category` (synced), only ids still in the list. `None` when unset, not
/// orderable ([`list_orderable`]) or locked. For a tag, same as [`tag_order`].
#[uniffi::export]
pub fn list_order(category: String) -> Option<Vec<String>> {
    let category = Category::from_key(&category)?;
    with_vault(|vault| Ok(vault.list_order(&category))).ok().flatten().map(|ids| ids.iter().map(ItemId::to_string).collect())
}

/// Stores the custom order of `category`. Synced. Unknown ids are dropped; an empty list clears
/// it. Ignored for lists that can't be ordered. For a tag, same as [`set_tag_order`].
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

/// Result of a drag (`keycove_core::listing::move_in_order`): `moving` ids are removed from
/// `visible` and reinserted as one block at `to_index`, a gap index counted BEFORE removal
/// (0 = before the first id; for a multi-id row, its first id's index). Ids not in `visible` are
/// ignored. Save with [`set_list_order`]; from another sort the list switches to custom.
#[uniffi::export]
pub fn move_in_order(visible: Vec<String>, moving: Vec<String>, to_index: u32) -> Vec<String> {
    keycove_core::listing::move_in_order(&visible, &moving, to_index as usize)
}

/// Creates an empty tag (`Parent/Name` nests it); it stays until [`delete_tag`]. `false` for an
/// empty name, an existing tag (any case) or past 500 created tags. Synced.
#[uniffi::export]
pub fn create_tag(path: String) -> Result<bool> {
    with_vault(|vault| Ok(vault.create_tag(&path)?))
}

/// Tag tree without nodes under a folded tag. `folded`: folded paths (any case); trees start open.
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

/// Whether any of `tags` is `filter` or lies under it (`Work/Servers` under `Work`).
#[uniffi::export]
pub fn has_tag(tags: Vec<String>, filter: String) -> bool {
    organize::has_tag(&tags, &filter)
}

/// Normalized tag: levels trimmed, empty levels dropped.
#[uniffi::export]
pub fn clean_tag(tag: String) -> String {
    organize::clean_tag(&tag)
}

/// Renames a tag and its subtags on every item; returns items changed (0 for a created-only tag).
/// Icons, orders and folds move along. Move the open tag with [`moved_tag_path`].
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

/// Removes a tag and its subtags from every item and deletes created ones; returns items changed.
/// Icons, orders and folds go too.
#[uniffi::export]
pub fn delete_tag(tag: String) -> Result<u32> {
    let changed = with_vault(|vault| Ok(organize::delete_tag(vault, &tag)? as u32))?;
    let _ = edit_folded(|folded| organize::drop_paths(folded, &tag));
    Ok(changed)
}

/// Path of the open tag after `from` was renamed to `to`; `None` when deleted (`to` empty): show All.
#[uniffi::export]
pub fn moved_tag_path(path: String, from: String, to: String) -> Option<String> {
    organize::moved_path(&path, &from, &to)
}

/// Tags of these items, unique case-insensitively, by name, in any state. For bulk "Remove tag".
#[uniffi::export]
pub fn tags_of_items(ids: Vec<String>) -> Result<Vec<String>> {
    let ids: Vec<ItemId> = ids.iter().filter_map(|id| parse_id(id).ok()).collect();
    with_vault(|vault| Ok(organize::tags_of_any(ids.iter().filter_map(|id| vault.entry(*id)).map(|entry| &entry.overview))))
}

fn local_prefs_path() -> Result<std::path::PathBuf> {
    crate::with_state(|state| Ok(state.dir.join(keycove_core::local::FILE)))
}

/// Edits the folded tags, sealed in the profile's local prefs.
fn edit_folded(edit: impl FnOnce(&[String]) -> Vec<String>) -> Result<Vec<String>> {
    let path = local_prefs_path()?;
    with_vault(|vault| {
        let prefs = keycove_core::local::LocalPrefs::update(vault, &path, |prefs| prefs.folded_tags = edit(&prefs.folded_tags))?;
        Ok(prefs.folded_tags)
    })
}

/// Folded tag paths, sealed per profile with the vault key. Fails `Locked` while locked.
#[uniffi::export]
pub fn folded_tags() -> Result<Vec<String>> {
    let path = local_prefs_path()?;
    with_vault(|vault| Ok(keycove_core::local::LocalPrefs::read(vault, &path).folded_tags))
}

/// Stores `folded` (cleaned, unique, by name); returns them as kept.
#[uniffi::export]
pub fn set_folded_tags(folded: Vec<String>) -> Result<Vec<String>> {
    edit_folded(|_| organize::clean_paths(&folded))
}

/// Toggles the fold of `path`. Returns the folded tags as kept.
#[uniffi::export]
pub fn toggle_folded_tag(path: String) -> Result<Vec<String>> {
    edit_folded(|folded| organize::toggle_folded(folded, &path))
}

/// Merges folded tags from the app's old plain preferences; then delete those. Idempotent.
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

/// Applies `action` and returns how many items changed (no-op items get no revision). `action`:
/// `favorite`, `unfavorite`, `archive`, `unarchive`, `trash`, `restore`, `add_tag`, `remove_tag`.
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

#[cfg(test)]
pub fn add_tag_to_items(ids: Vec<String>, tag: String) -> Result<u32> {
    bulk(ids, Bulk::AddTag(tag))
}

#[cfg(test)]
pub fn remove_tag_from_items(ids: Vec<String>, tag: String) -> Result<u32> {
    bulk(ids, Bulk::RemoveTag(tag))
}

/// Archives or unarchives these items.
#[uniffi::export]
pub fn set_items_archived(ids: Vec<String>, archived: bool) -> Result<u32> {
    bulk(ids, Bulk::Archive(archived))
}

/// Sets a renewal reminder every `days`, or turns it off (`None`).
#[uniffi::export]
pub fn set_renewal(id: String, days: Option<u32>) -> Result<()> {
    let id = parse_id(&id)?;
    with_vault(|vault| Ok(vault.edit_overview(id, |overview| overview.set_renew_every_days(days))?))
}

/// Marks an item renewed now, restarting its reminder.
#[uniffi::export]
pub fn mark_renewed(id: String) -> Result<()> {
    let id = parse_id(&id)?;
    with_vault(|vault| Ok(organize::mark_renewed(vault, id, keycove_core::now_ms())?))
}

/// Items with a reminder (outside trash, archive and locked sections), soonest due first. Blocking.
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

/// A renewal notification. Texts are generic on purpose (counts, never the item): the OS shows
/// them on the lock screen.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RenewalAlert {
    /// Ms since epoch, at the chosen local hour.
    pub at_ms: i64,
    /// Due by then, overdue included.
    pub due: u32,
    /// Due within a week after it, not yet due.
    pub soon: u32,
    /// Localized "Renewal reminder".
    pub title: String,
    /// "3 items are due for renewal", "1 item is due for renewal within a week"…
    pub body: String,
}

/// Replaces every previously scheduled renewal notification.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RenewalSchedule {
    /// Soonest first, at most 30, all in the future: one at `hour` per day something falls due.
    pub alerts: Vec<RenewalAlert>,
    /// Due now: shown in the app, not notified (else every unlock would notify).
    pub already_due: u32,
}

/// Notifications to schedule now (`keycove_core::organize::renewal_schedule`); call on unlock and
/// after items change, replacing earlier ones. `tz_offset_minutes`: east positive (Istanbul 180).
/// `hour`: `settings_defaults().renewal_hour`. Blocking.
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

/// Archived items (outside locked sections), by title.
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

/// Site login sorts: `name`, `username`, `recent`, `favorites`.
#[uniffi::export]
pub fn site_sorts() -> Vec<String> {
    organize::SiteSort::ALL.iter().map(|sort| sort.key().to_owned()).collect()
}

/// Sorts a site's logins like the desktop (title then username, username, last used, favourites
/// first); ties keep order, unknown sorts change nothing. Save with `set_site_order`.
#[uniffi::export]
pub fn sort_site_items(mut items: Vec<Item>, sort: String) -> Vec<Item> {
    if let Some(sort) = organize::SiteSort::from_key(&sort) {
        organize::sort_site(&mut items, sort);
    }
    items
}
