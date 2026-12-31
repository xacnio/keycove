// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tag paths, the archive and renewal reminders. Kept in overview extras, so older devices pass
//! them on unchanged.

use crate::model::{Details, Overview};
use crate::vault::UnlockedVault;
use crate::{ItemId, Result};

/// Splits a tag path into its levels.
pub const TAG_SEPARATOR: char = '/';

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// A reminder this many days ahead counts as soon.
pub const RENEWAL_SOON_DAYS: i64 = 7;

/// Renewal intervals offered, in days.
pub const RENEWAL_CHOICES: [u32; 6] = [30, 60, 90, 180, 365, 730];

/// The tag tree lists every level's whole path, so its size grows with depth times length.
const TAG_LEVELS_MAX: usize = 16;
const TAG_CHARS_MAX: usize = 256;

/// Each level trimmed, empty levels dropped: `" Work / /Servers "` → `Work/Servers`. Levels past
/// [`TAG_LEVELS_MAX`] and characters past [`TAG_CHARS_MAX`] are cut off.
pub fn clean_tag(tag: &str) -> String {
    let joined = tag
        .split(TAG_SEPARATOR)
        .map(str::trim)
        .filter(|level| !level.is_empty())
        .take(TAG_LEVELS_MAX)
        .collect::<Vec<_>>()
        .join("/");
    match joined.char_indices().nth(TAG_CHARS_MAX) {
        Some((end, _)) => joined[..end].trim_end_matches(|c: char| c == TAG_SEPARATOR || c.is_whitespace()).to_owned(),
        None => joined,
    }
}

/// Cleaned, without empties and case-insensitive repeats, order kept.
pub fn clean_tags<S: AsRef<str>>(tags: &[S]) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for tag in tags {
        let tag = clean_tag(tag.as_ref());
        if !tag.is_empty() && !kept.iter().any(|seen| seen.to_lowercase() == tag.to_lowercase()) {
            kept.push(tag);
        }
    }
    kept
}

/// Case-insensitive key of a tag path; tag icons are kept by it.
pub fn tag_key(path: &str) -> String {
    clean_tag(path).to_lowercase()
}

/// In picker order; `tag` is the default glyph. Unknown ids (newer builds) show the default.
pub const TAG_ICONS: [&str; 39] = [
    "tag", "star", "heart", "home", "user", "family", "work", "school", "bank", "wallet", "card", "cart", "gift",
    "game", "music", "film", "camera", "book", "chat", "mail", "phone", "globe", "cloud", "server", "code",
    "terminal", "database", "key", "shield", "lock", "wifi", "home_iot", "car", "plane", "health", "government",
    "crypto", "folder", "archive",
];

/// A tag icon colour with a shade per theme, both `0xRRGGBB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TagColor {
    /// Stored id: `red`, `blue`…
    pub id: &'static str,
    /// Show [`TagColor::name`] instead.
    pub english: &'static str,
    /// Light tint, at least 5:1 against `#14121c`.
    pub dark: u32,
    /// Deep tone, at least 5:1 against `#f4f3f8`.
    pub light: u32,
}

impl TagColor {
    /// Localized, for tooltips and screen readers.
    pub fn name(&self) -> &'static str {
        keycove_i18n::t(self.english)
    }

    pub fn value(&self, dark: bool) -> u32 {
        if dark { self.dark } else { self.light }
    }
}

/// In picker order. Each shade keeps 5:1 contrast with its theme background (4.5:1 on the glass
/// surfaces `#2a2638` and `#e6e4ee`). Unknown ids (newer builds) read as no colour.
pub const TAG_COLORS: [TagColor; 10] = [
    TagColor { id: "red", english: "Red", dark: 0xf87171, light: 0xc81e1e },
    TagColor { id: "orange", english: "Orange", dark: 0xfb923c, light: 0xb83d0a },
    TagColor { id: "amber", english: "Amber", dark: 0xfbbf24, light: 0x94580a },
    TagColor { id: "green", english: "Green", dark: 0x4ade80, light: 0x167537 },
    TagColor { id: "cyan", english: "Cyan", dark: 0x22d3ee, light: 0x0b6f8a },
    TagColor { id: "blue", english: "Blue", dark: 0x60a5fa, light: 0x1d4ed8 },
    TagColor { id: "indigo", english: "Indigo", dark: 0x8b93f9, light: 0x4338ca },
    TagColor { id: "purple", english: "Purple", dark: 0xc084fc, light: 0x7e22ce },
    TagColor { id: "pink", english: "Pink", dark: 0xf472b6, light: 0xbe185d },
    TagColor { id: "gray", english: "Gray", dark: 0xa1a1aa, light: 0x52525b },
];

/// `None` for an unknown id.
pub fn tag_color_of(id: &str) -> Option<&'static TagColor> {
    TAG_COLORS.iter().find(|color| color.id == id)
}

/// `None` for an unknown id: draw the icon's usual colour.
pub fn tag_color(id: &str, dark: bool) -> Option<u32> {
    tag_color_of(id).map(|color| color.value(dark))
}

/// `tag` is `filter` or under it (`Work/Servers` is under `Work`), ignoring case.
pub fn tag_within(tag: &str, filter: &str) -> bool {
    let tag = clean_tag(tag).to_lowercase();
    let filter = clean_tag(filter).to_lowercase();
    !filter.is_empty() && (tag == filter || tag.starts_with(&format!("{filter}{TAG_SEPARATOR}")))
}

pub fn has_tag<S: AsRef<str>>(tags: &[S], filter: &str) -> bool {
    tags.iter().any(|tag| tag_within(tag.as_ref(), filter))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagNode {
    /// Full path as first spelled: `Work/Servers`.
    pub path: String,
    /// Last level: `Servers`.
    pub name: String,
    /// 0 at the top.
    pub depth: u32,
    /// Items with this tag or one under it, each once.
    pub count: u32,
    pub has_children: bool,
    /// Chosen icon for this exact path. Set by [`vault_tag_tree`] and [`fill_tag_icons`].
    pub icon: Option<String>,
    /// Chosen colour id for this exact path. Set by [`vault_tag_tree`] and [`fill_tag_colors`].
    pub color: Option<String>,
}

/// Each node gets its own path's icon; tags under it don't inherit it.
pub fn fill_tag_icons(nodes: &mut [TagNode], icons: &std::collections::BTreeMap<String, String>) {
    for node in nodes {
        node.icon = icons.get(&tag_key(&node.path)).cloned();
    }
}

/// Each node gets its own path's colour; tags under it don't inherit it.
pub fn fill_tag_colors(nodes: &mut [TagNode], colors: &std::collections::BTreeMap<String, String>) {
    for node in nodes {
        node.color = colors.get(&tag_key(&node.path)).cloned();
    }
}

/// Tags of items outside a locked section plus made tags, with icons and colours.
pub fn vault_tag_tree(vault: &UnlockedVault) -> Vec<TagNode> {
    let prefs = vault.prefs();
    let overviews = vault.entries().iter().filter(|entry| !entry.locked).map(|entry| &entry.overview);
    let mut nodes = tag_tree_with(overviews, &prefs.made_tag_paths());
    fill_tag_icons(&mut nodes, &prefs.tag_icon_map());
    fill_tag_colors(&mut nodes, &prefs.tag_color_map());
    nodes
}

/// With parent levels, depth first by name (ignoring case, first spelling kept).
/// Trashed and archived items don't count.
pub fn tag_tree<'a>(overviews: impl IntoIterator<Item = &'a Overview>) -> Vec<TagNode> {
    tag_tree_with(overviews, &[] as &[&str])
}

/// [`tag_tree`] plus tags `made` without items (count 0 when none carry them). Their spelling wins.
pub fn tag_tree_with<'a, S: AsRef<str>>(overviews: impl IntoIterator<Item = &'a Overview>, made: &[S]) -> Vec<TagNode> {
    // path (lowercase) -> (spelling, items under it)
    let mut paths: std::collections::BTreeMap<String, (String, std::collections::BTreeSet<usize>)> =
        std::collections::BTreeMap::new();
    for tag in made {
        let tag = clean_tag(tag.as_ref());
        let levels: Vec<&str> = tag.split(TAG_SEPARATOR).filter(|level| !level.is_empty()).collect();
        for depth in 1..=levels.len() {
            let path = levels[..depth].join("/");
            paths.entry(path.to_lowercase()).or_insert_with(|| (path.clone(), Default::default()));
        }
    }
    for (index, overview) in overviews.into_iter().enumerate() {
        if overview.trashed || overview.archived() {
            continue;
        }
        for tag in &overview.tags {
            let tag = clean_tag(tag);
            let levels: Vec<&str> = tag.split(TAG_SEPARATOR).filter(|level| !level.is_empty()).collect();
            for depth in 1..=levels.len() {
                let path = levels[..depth].join("/");
                let entry = paths.entry(path.to_lowercase()).or_insert_with(|| (path.clone(), Default::default()));
                entry.1.insert(index);
            }
        }
    }
    // The separator sorting lowest puts each tag right before its children.
    let mut keys: Vec<&String> = paths.keys().collect();
    keys.sort_by(|a, b| {
        let a = a.replace(TAG_SEPARATOR, "\u{1}");
        let b = b.replace(TAG_SEPARATOR, "\u{1}");
        a.cmp(&b)
    });
    let mut nodes = Vec::with_capacity(keys.len());
    for (position, key) in keys.iter().enumerate() {
        let (path, items) = &paths[*key];
        let depth = path.matches(TAG_SEPARATOR).count() as u32;
        let has_children = keys
            .get(position + 1)
            .is_some_and(|next| next.starts_with(&format!("{key}{TAG_SEPARATOR}")));
        nodes.push(TagNode {
            path: path.clone(),
            name: path.rsplit(TAG_SEPARATOR).next().unwrap_or(path).to_owned(),
            depth,
            count: items.len() as u32,
            has_children,
            icon: None,
            color: None,
        });
    }
    nodes
}

/// Hides nodes under a folded tag. `folded` holds paths in any case; unknown ones are ignored.
pub fn shown_tags<'a, S: AsRef<str>>(nodes: &'a [TagNode], folded: &[S]) -> Vec<&'a TagNode> {
    let folded: Vec<String> = folded.iter().map(|path| clean_tag(path.as_ref()).to_lowercase()).collect();
    let mut shown = Vec::with_capacity(nodes.len());
    // The folded node whose subtree is being skipped.
    let mut skipping: Option<String> = None;
    for node in nodes {
        let path = node.path.to_lowercase();
        if let Some(under) = &skipping {
            if path.starts_with(&format!("{under}{TAG_SEPARATOR}")) {
                continue;
            }
            skipping = None;
        }
        shown.push(node);
        if node.has_children && folded.contains(&path) {
            skipping = Some(path);
        }
    }
    shown
}

/// Each once, by name (first spelling kept). Trashed and archived items don't count.
pub fn tags_of<'a>(overviews: impl IntoIterator<Item = &'a Overview>) -> Vec<String> {
    tags_of_any(overviews.into_iter().filter(|overview| overview.active()))
}

/// [`tags_of`] including trashed and archived items (the bulk "Remove tag" picker).
pub fn tags_of_any<'a>(overviews: impl IntoIterator<Item = &'a Overview>) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for overview in overviews {
        for tag in &overview.tags {
            let tag = clean_tag(tag);
            if !tag.is_empty() && seen.insert(tag.to_lowercase()) {
                tags.push(tag);
            }
        }
    }
    tags.sort_by_cached_key(|tag| tag.to_lowercase());
    tags
}

/// Tags the editors suggest: items outside a locked section plus made tags, by name.
pub fn vault_tags(vault: &UnlockedVault) -> Vec<String> {
    let mut tags = tags_of(vault.entries().iter().filter(|entry| !entry.locked).map(|entry| &entry.overview));
    let mut seen: std::collections::HashSet<String> = tags.iter().map(|tag| tag.to_lowercase()).collect();
    for made in vault.made_tags() {
        if seen.insert(made.to_lowercase()) {
            tags.push(made);
        }
    }
    tags.sort_by_cached_key(|tag| tag.to_lowercase());
    tags
}

/// Renames a tag and those under it on every item (`Work` → `Job` makes `Work/Servers`
/// `Job/Servers`). Icons, colours and made tags move along. Returns the items changed.
pub fn rename_tag(vault: &mut UnlockedVault, from: &str, to: &str) -> Result<usize> {
    let from = clean_tag(from);
    let to = clean_tag(to);
    if from.is_empty() || from == to {
        return Ok(0);
    }
    let changes: Vec<(ItemId, Vec<String>)> = vault
        .entries()
        .iter()
        .filter(|entry| has_tag(&entry.overview.tags, &from))
        .map(|entry| {
            let renamed: Vec<String> = entry
                .overview
                .tags
                .iter()
                // Renamed to nothing: the tag (and those under it) is taken off.
                .filter_map(|tag| moved_path(tag, &from, &to))
                .collect();
            (entry.id, clean_tags(&renamed))
        })
        .collect();
    for (id, tags) in &changes {
        vault.edit_overview(*id, |overview| overview.tags = tags.clone())?;
    }
    vault.move_tag_prefs(&from, &to)?;
    Ok(changes.len())
}

/// `path` after renaming `from` to `to`; `None` if renamed to nothing. Compared per level ignoring
/// case, so a lowercase that grows (like "İ") still moves. The result is cleaned.
pub fn moved_path(path: &str, from: &str, to: &str) -> Option<String> {
    let path = clean_tag(path);
    if !tag_within(&path, from) {
        return Some(path);
    }
    let to = clean_tag(to);
    if to.is_empty() {
        return None;
    }
    let depth = clean_tag(from).split(TAG_SEPARATOR).count();
    let rest: Vec<&str> = path.split(TAG_SEPARATOR).skip(depth).collect();
    Some(if rest.is_empty() { to } else { format!("{to}{TAG_SEPARATOR}{}", rest.join("/")) })
}

/// Cleaned, each once ignoring case (first spelling kept), by name.
fn path_list(paths: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for path in paths {
        if !path.is_empty() && !list.iter().any(|kept| kept.to_lowercase() == path.to_lowercase()) {
            list.push(path);
        }
    }
    list.sort_by_cached_key(|path| path.to_lowercase());
    list
}

/// Tidies a stored folded-tags list.
pub fn clean_paths<S: AsRef<str>>(paths: &[S]) -> Vec<String> {
    path_list(paths.iter().map(|path| clean_tag(path.as_ref())))
}

/// Toggles `path` in the folded list (any case). Returns it cleaned, by name.
pub fn toggle_folded<S: AsRef<str>>(folded: &[S], path: &str) -> Vec<String> {
    let path = clean_tag(path);
    let key = path.to_lowercase();
    let had = folded.iter().any(|kept| clean_tag(kept.as_ref()).to_lowercase() == key);
    let kept = folded.iter().map(|kept| clean_tag(kept.as_ref())).filter(|kept| kept.to_lowercase() != key);
    if had { path_list(kept) } else { path_list(kept.chain(std::iter::once(path))) }
}

/// Folded tags after [`rename_tag`]; move the open tag the same way.
pub fn rename_paths<S: AsRef<str>>(folded: &[S], from: &str, to: &str) -> Vec<String> {
    path_list(folded.iter().filter_map(|path| moved_path(path.as_ref(), from, to)))
}

/// Folded tags without `path` and its children; call with [`delete_tag`].
pub fn drop_paths<S: AsRef<str>>(folded: &[S], path: &str) -> Vec<String> {
    rename_paths(folded, path, "")
}

/// Removes a tag and its children from every item, made tags too. Returns the items changed.
pub fn delete_tag(vault: &mut UnlockedVault, tag: &str) -> Result<usize> {
    rename_tag(vault, tag, "")
}

/// Adds `tag` where missing. Returns how many changed.
pub fn add_tag(vault: &mut UnlockedVault, ids: &[ItemId], tag: &str) -> Result<usize> {
    let tag = clean_tag(tag);
    if tag.is_empty() {
        return Ok(0);
    }
    let mut changed = 0;
    for id in ids {
        let Some(entry) = vault.entry(*id) else { continue };
        if entry.overview.tags.iter().any(|have| clean_tag(have).to_lowercase() == tag.to_lowercase()) {
            continue;
        }
        vault.edit_overview(*id, |overview| {
            overview.tags.push(tag.clone());
            overview.tags = clean_tags(&overview.tags);
        })?;
        changed += 1;
    }
    Ok(changed)
}

/// Exactly `tag`, not those under it.
pub fn remove_tag(vault: &mut UnlockedVault, ids: &[ItemId], tag: &str) -> Result<usize> {
    let tag = clean_tag(tag).to_lowercase();
    let mut changed = 0;
    for id in ids {
        let Some(entry) = vault.entry(*id) else { continue };
        if !entry.overview.tags.iter().any(|have| clean_tag(have).to_lowercase() == tag) {
            continue;
        }
        vault.edit_overview(*id, |overview| overview.tags.retain(|have| clean_tag(have).to_lowercase() != tag))?;
        changed += 1;
    }
    Ok(changed)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bulk {
    Favorite(bool),
    Archive(bool),
    /// `true` to trash, `false` to restore.
    Trash(bool),
    AddTag(String),
    RemoveTag(String),
}

/// Unchanged items get no new revision. Returns how many changed.
pub fn apply(vault: &mut UnlockedVault, ids: &[ItemId], action: &Bulk) -> Result<usize> {
    match action {
        Bulk::AddTag(tag) => add_tag(vault, ids, tag),
        Bulk::RemoveTag(tag) => remove_tag(vault, ids, tag),
        Bulk::Favorite(on) | Bulk::Archive(on) | Bulk::Trash(on) => {
            let mut changed = 0;
            for id in ids {
                let Some(entry) = vault.entry(*id) else { continue };
                let overview = &entry.overview;
                let now = match action {
                    Bulk::Favorite(_) => overview.favorite,
                    Bulk::Archive(_) => overview.archived(),
                    _ => overview.trashed,
                };
                if now == *on {
                    continue;
                }
                vault.edit_overview(*id, |overview| match action {
                    Bulk::Favorite(_) => overview.favorite = *on,
                    Bulk::Archive(_) => overview.set_archived(*on),
                    _ => overview.trashed = *on,
                })?;
                changed += 1;
            }
            Ok(changed)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Renewal {
    pub every_days: u32,
    /// Last password change or mark, ms since the epoch.
    pub renewed_at: i64,
    /// ms since the epoch.
    pub due_at: i64,
    /// 0 or less once due.
    pub days_left: i64,
}

impl Renewal {
    pub fn due(&self) -> bool {
        self.days_left <= 0
    }

    /// Due within [`RENEWAL_SOON_DAYS`], not yet due.
    pub fn soon(&self) -> bool {
        !self.due() && self.days_left <= RENEWAL_SOON_DAYS
    }
}

/// Latest of creation, a password change (history) and being marked renewed.
pub fn renewed_at(overview: &Overview, details: Option<&Details>) -> i64 {
    let changed = details
        .and_then(|details| details.password_history.iter().map(|past| past.replaced_at).max())
        .unwrap_or(i64::MIN);
    overview.created_at.max(changed).max(overview.marked_renewed_at().unwrap_or(i64::MIN))
}

pub fn renewal(overview: &Overview, details: Option<&Details>, now_ms: i64) -> Option<Renewal> {
    let every_days = overview.renew_every_days()?;
    let renewed_at = renewed_at(overview, details);
    let due_at = renewed_at.saturating_add(i64::from(every_days) * DAY_MS);
    let left = due_at - now_ms;
    // Rounded up: due in half a day is "1 day left"; due a moment ago is 0.
    let days_left = if left > 0 { (left + DAY_MS - 1) / DAY_MS } else { left / DAY_MS };
    Some(Renewal { every_days, renewed_at, due_at, days_left })
}

/// Not trashed or archived, soonest due first.
pub fn renewals(vault: &UnlockedVault, now_ms: i64) -> Result<Vec<(ItemId, Renewal)>> {
    let mut found = Vec::new();
    for entry in vault.entries() {
        let overview = &entry.overview;
        if overview.trashed || overview.archived() || overview.renew_every_days().is_none() {
            continue;
        }
        // Locked section items: only the overview's times are available.
        let details = if entry.locked { None } else { vault.details(entry.id).ok() };
        if let Some(renewal) = renewal(overview, details.as_ref(), now_ms) {
            found.push((entry.id, renewal));
        }
    }
    found.sort_by_key(|(_, renewal)| renewal.due_at);
    Ok(found)
}

/// Restarts the reminder from now.
pub fn mark_renewed(vault: &mut UnlockedVault, id: ItemId, now_ms: i64) -> Result<()> {
    vault.edit_overview(id, |overview| overview.set_marked_renewed_at(Some(now_ms)))
}

// Renewal notifications are scheduled while the vault is open. The text says how many, never
// which: the OS shows it on the lock screen.

/// iOS keeps at most 64 pending per app; a month of mornings is plenty between unlocks.
pub const RENEWAL_ALERTS_MAX: usize = 30;

const HOUR_MS: i64 = 60 * 60 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenewalAlert {
    /// ms since the epoch, at the chosen local hour.
    pub at_ms: i64,
    /// Reminders due by then, late ones included.
    pub due: u32,
    /// Coming due within [`RENEWAL_SOON_DAYS`] after it.
    pub soon: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RenewalSchedule {
    /// Soonest first, at most [`RENEWAL_ALERTS_MAX`], all in the future.
    pub alerts: Vec<RenewalAlert>,
    /// Due now: shown by the app, no notification of their own (it would fire at every unlock).
    pub already_due: u32,
}

/// The first `hour` o'clock (local time, `tz_offset_minutes` east of UTC) at or after `at_ms`.
fn next_local_hour(at_ms: i64, tz_offset_minutes: i32, hour: u32) -> i64 {
    let offset = i64::from(tz_offset_minutes) * 60_000;
    let local = at_ms.saturating_add(offset);
    let mut alert = local.div_euclid(DAY_MS) * DAY_MS + i64::from(hour.min(23)) * HOUR_MS;
    if alert < local {
        alert += DAY_MS;
    }
    alert - offset
}

/// One alert at `hour` local time on each day a reminder falls due or comes within the week.
/// `tz_offset_minutes` is the current offset, so a DST change shifts later alerts until the next
/// unlock. Same-hour alerts merge; only times after `now_ms` count.
pub fn renewal_alerts<'a>(
    renewals: impl IntoIterator<Item = &'a Renewal>,
    now_ms: i64,
    tz_offset_minutes: i32,
    hour: u32,
) -> RenewalSchedule {
    let due_ats: Vec<i64> = renewals.into_iter().map(|renewal| renewal.due_at).collect();
    let span = RENEWAL_SOON_DAYS * DAY_MS;
    let mut times: Vec<i64> = due_ats
        .iter()
        .flat_map(|due_at| [due_at.saturating_sub(span), *due_at])
        .filter(|moment| *moment > now_ms)
        .map(|moment| next_local_hour(moment, tz_offset_minutes, hour))
        .collect();
    times.sort_unstable();
    times.dedup();
    times.truncate(RENEWAL_ALERTS_MAX);
    let count = |keep: &dyn Fn(i64) -> bool| due_ats.iter().filter(|due_at| keep(**due_at)).count() as u32;
    RenewalSchedule {
        alerts: times
            .into_iter()
            .map(|at_ms| RenewalAlert {
                at_ms,
                due: count(&|due_at| due_at <= at_ms),
                soon: count(&|due_at| due_at > at_ms && due_at - at_ms <= span),
            })
            .collect(),
        already_due: count(&|due_at| due_at <= now_ms),
    }
}

/// [`renewal_alerts`] for [`renewals`], always without protected-section items so the schedule
/// doesn't depend on whether the section was open. Decrypts details: call off the main thread.
pub fn renewal_schedule(vault: &UnlockedVault, now_ms: i64, tz_offset_minutes: i32, hour: u32) -> Result<RenewalSchedule> {
    let sectioned = vault.section_state() != crate::vault::SectionState::Off;
    let kept: Vec<Renewal> = renewals(vault, now_ms)?
        .into_iter()
        .filter(|(id, _)| {
            vault
                .entry(*id)
                .is_some_and(|entry| !entry.locked && !(sectioned && entry.overview.kind.goes_in_section()))
        })
        .map(|(_, renewal)| renewal)
        .collect();
    Ok(renewal_alerts(&kept, now_ms, tz_offset_minutes, hour))
}

/// Localized and generic on purpose: no title, username or site (the OS shows it when locked).
pub fn renewal_alert_text(alert: &RenewalAlert) -> (String, String) {
    renewal_alert_text_in(keycove_i18n::current(), alert)
}

/// [`renewal_alert_text`] in `lang`.
pub fn renewal_alert_text_in(lang: keycove_i18n::Lang, alert: &RenewalAlert) -> (String, String) {
    use keycove_i18n::fill;
    let t = |text: &'static str| lang.translate(text);
    let (due, soon) = (alert.due, alert.soon);
    let body = match (due, soon) {
        (0, soon) => fill(t("{soon} {soon|item is|items are} due for renewal within a week"), &[("soon", &soon)]),
        (due, 0) => fill(t("{due} {due|item is|items are} due for renewal"), &[("due", &due)]),
        (due, soon) => fill(
            t("{due} {due|item is|items are} due for renewal, {soon} more within a week"),
            &[("due", &due), ("soon", &soon)],
        ),
    };
    (t("Renewal reminder").to_owned(), body)
}

impl Overview {
    /// `true` on archived items.
    pub const ARCHIVED_KEY: &'static str = "archived";
    /// Absent when off.
    pub const RENEW_EVERY_KEY: &'static str = "renew_every_days";
    /// ms since the epoch.
    pub const RENEWED_KEY: &'static str = "renewed_at";

    pub fn archived(&self) -> bool {
        self.extra.get(Self::ARCHIVED_KEY).and_then(serde_json::Value::as_bool) == Some(true)
    }

    pub fn set_archived(&mut self, archived: bool) {
        if archived {
            self.extra.insert(Self::ARCHIVED_KEY.to_owned(), serde_json::Value::Bool(true));
        } else {
            self.extra.remove(Self::ARCHIVED_KEY);
        }
    }

    /// Neither trashed nor archived.
    pub fn active(&self) -> bool {
        !self.trashed && !self.archived()
    }

    pub fn renew_every_days(&self) -> Option<u32> {
        self.extra
            .get(Self::RENEW_EVERY_KEY)
            .and_then(serde_json::Value::as_u64)
            .and_then(|days| u32::try_from(days).ok())
            .filter(|days| *days > 0)
    }

    /// `None` or 0 turns it off.
    pub fn set_renew_every_days(&mut self, days: Option<u32>) {
        match days.filter(|days| *days > 0) {
            Some(days) => self.extra.insert(Self::RENEW_EVERY_KEY.to_owned(), serde_json::Value::from(days)),
            None => self.extra.remove(Self::RENEW_EVERY_KEY),
        };
    }

    pub fn marked_renewed_at(&self) -> Option<i64> {
        self.extra.get(Self::RENEWED_KEY).and_then(serde_json::Value::as_i64)
    }

    pub fn set_marked_renewed_at(&mut self, at: Option<i64>) {
        match at {
            Some(at) => self.extra.insert(Self::RENEWED_KEY.to_owned(), serde_json::Value::from(at)),
            None => self.extra.remove(Self::RENEWED_KEY),
        };
    }
}

/// One-tap sort orders for a site's logins (dragging fine-tunes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SiteSort {
    /// By title, then username.
    Name,
    Username,
    /// Last used first (or last changed, when never used).
    Recent,
    /// Favourites first, order otherwise kept.
    Favorites,
}

impl SiteSort {
    pub const ALL: [SiteSort; 4] = [SiteSort::Name, SiteSort::Username, SiteSort::Recent, SiteSort::Favorites];

    pub fn key(self) -> &'static str {
        match self {
            SiteSort::Name => "name",
            SiteSort::Username => "username",
            SiteSort::Recent => "recent",
            SiteSort::Favorites => "favorites",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|sort| sort.key() == key.trim())
    }
}

/// What [`sort_site`] reads of a login.
pub trait SiteMember {
    fn title(&self) -> &str;
    fn subtitle(&self) -> &str;
    /// `None` or 0 when never.
    fn used_at(&self) -> Option<i64>;
    fn updated_at(&self) -> i64;
    fn favorite(&self) -> bool;
}

impl SiteMember for Overview {
    fn title(&self) -> &str {
        &self.title
    }
    fn subtitle(&self) -> &str {
        &self.subtitle
    }
    fn used_at(&self) -> Option<i64> {
        self.used_at
    }
    fn updated_at(&self) -> i64 {
        self.updated_at
    }
    fn favorite(&self) -> bool {
        self.favorite
    }
}

/// Stable sort; text compares folded (case, Turkish letters, accents). Save as the site's ranks.
pub fn sort_site<T: SiteMember>(members: &mut [T], sort: SiteSort) {
    use crate::listing::fold;
    let recent = |member: &T| member.used_at().filter(|at| *at > 0).unwrap_or_else(|| member.updated_at());
    match sort {
        SiteSort::Name => members.sort_by_cached_key(|member| (fold(member.title()), fold(member.subtitle()))),
        SiteSort::Username => members.sort_by_cached_key(|member| fold(member.subtitle())),
        SiteSort::Recent => members.sort_by_key(|member| std::cmp::Reverse(recent(member))),
        SiteSort::Favorites => members.sort_by_key(|member| !member.favorite()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ItemKind, PastPassword};
    use crate::SecretString;

    fn tagged(tags: &[&str]) -> Overview {
        let mut overview = Overview::new(ItemKind::Login, "x");
        overview.tags = tags.iter().map(|tag| (*tag).to_owned()).collect();
        overview
    }

    #[test]
    fn cleans_tags() {
        assert_eq!(clean_tag(" Work / /Servers "), "Work/Servers");
        assert_eq!(clean_tag("/"), "");
        assert_eq!(clean_tags(&["a", "A", " ", "b/c", "B/C/"]), vec!["a", "b/c"]);
    }

    #[test]
    fn a_tag_takes_in_those_under_it() {
        assert!(tag_within("Work/Servers", "work"));
        assert!(tag_within("Work", "Work"));
        assert!(!tag_within("Workshop", "Work"));
        assert!(!tag_within("Work", "Work/Servers"));
        assert!(has_tag(&["Home", "Work/Servers/Db"], "Work/Servers"));
    }

    #[test]
    fn builds_the_tree_depth_first() {
        let items = [tagged(&["Work/Servers"]), tagged(&["work", "Home"]), tagged(&["Work/Mail", "Work/Servers/Db"])];
        let tree = tag_tree(&items);
        let shown: Vec<(&str, u32, u32, bool)> =
            tree.iter().map(|node| (node.path.as_str(), node.depth, node.count, node.has_children)).collect();
        assert_eq!(
            shown,
            vec![
                ("Home", 0, 1, false),
                ("Work", 0, 3, true),
                ("Work/Mail", 1, 1, false),
                ("Work/Servers", 1, 2, true),
                ("Work/Servers/Db", 2, 1, false),
            ]
        );
        assert_eq!(tree[3].name, "Servers");
    }

    #[test]
    fn archived_and_trashed_items_stay_out_of_the_tree() {
        let mut archived = tagged(&["Old"]);
        archived.set_archived(true);
        let mut trashed = tagged(&["Gone"]);
        trashed.trashed = true;
        assert!(tag_tree(&[archived, trashed]).is_empty());
    }

    #[test]
    fn archive_flag_round_trips_through_extra() {
        let mut overview = Overview::new(ItemKind::Note, "n");
        assert!(overview.active());
        overview.set_archived(true);
        let json = serde_json::to_string(&overview).unwrap();
        assert!(json.contains("\"archived\":true"));
        let back: Overview = serde_json::from_str(&json).unwrap();
        assert!(back.archived() && !back.active());
        overview.set_archived(false);
        assert!(!serde_json::to_string(&overview).unwrap().contains("archived"));
    }

    #[test]
    fn renewal_counts_from_the_last_change() {
        let mut overview = Overview::new(ItemKind::Login, "x");
        overview.created_at = 0;
        assert!(renewal(&overview, None, 0).is_none());
        overview.set_renew_every_days(Some(30));
        let due = renewal(&overview, None, 29 * DAY_MS).unwrap();
        assert_eq!(due.days_left, 1);
        assert!(due.soon() && !due.due());
        let late = renewal(&overview, None, 33 * DAY_MS).unwrap();
        assert!(late.due());
        assert_eq!(late.days_left, -3);

        let mut details = Details::default();
        details.password_history.push(PastPassword { password: SecretString::new("old"), replaced_at: 20 * DAY_MS });
        assert_eq!(renewal(&overview, Some(&details), 33 * DAY_MS).unwrap().days_left, 17);

        overview.set_marked_renewed_at(Some(32 * DAY_MS));
        assert_eq!(renewal(&overview, Some(&details), 33 * DAY_MS).unwrap().days_left, 29);
        overview.set_renew_every_days(Some(0));
        assert!(renewal(&overview, None, 0).is_none());
    }

    const H: i64 = HOUR_MS;
    /// Midnight UTC, 2025-12-21.
    const BASE: i64 = 1_766_275_200_000;

    fn due_at(due_at: i64) -> Renewal {
        Renewal { every_days: 30, renewed_at: due_at - 30 * DAY_MS, due_at, days_left: 0 }
    }

    fn alerts_of(due: &[i64], now: i64, offset: i32) -> Vec<(i64, u32, u32)> {
        let renewals: Vec<Renewal> = due.iter().map(|at| due_at(*at)).collect();
        renewal_alerts(&renewals, now, offset, 10).alerts.into_iter().map(|alert| (alert.at_ms, alert.due, alert.soon)).collect()
    }

    #[test]
    fn alerts_come_once_a_day_at_the_hour() {
        // Two fall due before 10:00 the same day, one after it: that one waits for the next morning.
        let due = [BASE + 20 * DAY_MS + 2 * H, BASE + 20 * DAY_MS + 9 * H, BASE + 20 * DAY_MS + 11 * H];
        assert_eq!(
            alerts_of(&due, BASE, 0),
            [
                (BASE + 13 * DAY_MS + 10 * H, 0, 2),
                (BASE + 14 * DAY_MS + 10 * H, 0, 3),
                (BASE + 20 * DAY_MS + 10 * H, 2, 1),
                (BASE + 21 * DAY_MS + 10 * H, 3, 0),
            ]
        );
    }

    #[test]
    fn alerts_count_what_the_lists_show_then() {
        // Coming within the week exactly at the hour counts then (at or after).
        let due = BASE + 10 * DAY_MS + 10 * H;
        let alerts = alerts_of(&[due], BASE, 0);
        assert_eq!(alerts, [(BASE + 3 * DAY_MS + 10 * H, 0, 1), (due, 1, 0)]);
        let mut overview = Overview::new(ItemKind::Login, "x");
        overview.created_at = due - 30 * DAY_MS;
        overview.set_renew_every_days(Some(30));
        let at_first = renewal(&overview, None, alerts[0].0).unwrap();
        assert!(at_first.soon() && at_first.days_left == RENEWAL_SOON_DAYS);
        assert!(renewal(&overview, None, alerts[0].0 - 1).unwrap().days_left > RENEWAL_SOON_DAYS);
        assert!(renewal(&overview, None, alerts[1].0).unwrap().due());
    }

    #[test]
    fn what_is_past_gets_no_alert() {
        let now = BASE + 9 * H;
        // Due an hour ago, soon already, and due in 10 days.
        let due = [now - H, now + 3 * DAY_MS, now + 10 * DAY_MS];
        let renewals: Vec<Renewal> = due.iter().map(|at| due_at(*at)).collect();
        let schedule = renewal_alerts(&renewals, now, 0, 10);
        assert_eq!(schedule.already_due, 1);
        let alerts: Vec<(i64, u32, u32)> = schedule.alerts.iter().map(|alert| (alert.at_ms, alert.due, alert.soon)).collect();
        assert_eq!(
            alerts,
            [(BASE + 3 * DAY_MS + 10 * H, 2, 1), (BASE + 10 * DAY_MS + 10 * H, 3, 0)]
        );
        assert!(schedule.alerts.iter().all(|alert| alert.at_ms > now));
        assert_eq!(renewal_alerts(&[] as &[Renewal], now, 0, 10), RenewalSchedule::default());
    }

    #[test]
    fn at_most_thirty_alerts_soonest_first() {
        let due: Vec<i64> = (0..40).map(|day| BASE + (30 + day * 9) * DAY_MS + 12 * H).collect();
        let alerts = alerts_of(&due, BASE, 0);
        assert_eq!(alerts.len(), RENEWAL_ALERTS_MAX);
        assert!(alerts.windows(2).all(|pair| pair[0].0 < pair[1].0));
        assert_eq!(alerts[0], (BASE + 24 * DAY_MS + 10 * H, 0, 1));
    }

    #[test]
    fn alerts_follow_the_local_clock() {
        // Istanbul (UTC+3): 10:00 there is 07:00 UTC.
        let istanbul = 180;
        let due = [BASE + 20 * DAY_MS + 6 * H, BASE + 30 * DAY_MS + 8 * H];
        let times: Vec<i64> = alerts_of(&due, BASE, istanbul).into_iter().map(|alert| alert.0).collect();
        assert_eq!(
            times,
            [BASE + 13 * DAY_MS + 7 * H, BASE + 20 * DAY_MS + 7 * H, BASE + 24 * DAY_MS + 7 * H, BASE + 31 * DAY_MS + 7 * H]
        );
        // New York (UTC-5): 03:00 UTC is 22:00 the day before there, so 10:00 that next day (15:00 UTC).
        let times: Vec<i64> = alerts_of(&[BASE + 20 * DAY_MS + 3 * H], BASE, -300).into_iter().map(|alert| alert.0).collect();
        assert_eq!(times, [BASE + 13 * DAY_MS + 15 * H, BASE + 20 * DAY_MS + 15 * H]);
        // Another hour; an impossible one is 23:00.
        let renewals = [due_at(BASE + 20 * DAY_MS)];
        assert_eq!(renewal_alerts(&renewals, BASE, 0, 8).alerts[1].at_ms, BASE + 20 * DAY_MS + 8 * H);
        assert_eq!(renewal_alerts(&renewals, BASE, 0, 99).alerts[1].at_ms, BASE + 20 * DAY_MS + 23 * H);
    }

    #[test]
    fn the_vault_schedule_leaves_out_trash_archive_and_the_section() {
        use crate::vault::{SectionPassword, Vault};
        use keycove_crypto::{KdfParams, SecretBytes};
        let dir = tempfile::tempdir().unwrap();
        let (mut vault, secret_key) =
            Vault::create_with(&dir.path().join("v"), &SecretBytes::from_slice(b"pw"), KdfParams::MINIMUM).unwrap();
        let now = crate::now_ms();
        let reminded = |kind: ItemKind, days_ago: i64| {
            let mut overview = Overview::new(kind, "x");
            overview.created_at = now - days_ago * DAY_MS;
            overview.set_renew_every_days(Some(30));
            overview
        };
        let mut trashed = reminded(ItemKind::Login, 40);
        trashed.trashed = true;
        let mut archived = reminded(ItemKind::Login, 40);
        archived.set_archived(true);
        vault
            .add_many(vec![
                (reminded(ItemKind::Login, 40), Details::default()),
                (reminded(ItemKind::Note, 20), Details::default()),
                (trashed, Details::default()),
                (archived, Details::default()),
                (reminded(ItemKind::Server, 40), Details::default()),
                (Overview::new(ItemKind::Login, "no reminder"), Details::default()),
            ])
            .unwrap();
        let schedule = |vault: &UnlockedVault| renewal_schedule(vault, now, 0, 10).unwrap();
        let before = schedule(&vault);
        assert_eq!(before.already_due, 2, "the login and the server");

        vault.create_section(&SectionPassword::fast(&SecretBytes::from_slice(b"s"), &secret_key).unwrap()).unwrap();
        let open = schedule(&vault);
        assert_eq!(open.already_due, 1, "the server is in the section");
        assert_eq!(open.alerts.len(), 2, "the note comes within the week, then falls due");
        assert_eq!((open.alerts[0].due, open.alerts[0].soon), (1, 1));
        vault.lock_section().unwrap();
        assert_eq!(schedule(&vault), open, "the same whether the section is open or not");
    }

    #[test]
    fn alert_texts_name_no_item() {
        use keycove_i18n::Lang;
        let text = |lang: Lang, due: u32, soon: u32| renewal_alert_text_in(lang, &RenewalAlert { at_ms: 0, due, soon });
        assert_eq!(text(Lang::En, 1, 0), ("Renewal reminder".to_owned(), "1 item is due for renewal".to_owned()));
        assert_eq!(text(Lang::En, 3, 0).1, "3 items are due for renewal");
        assert_eq!(text(Lang::En, 0, 1).1, "1 item is due for renewal within a week");
        assert_eq!(text(Lang::En, 0, 4).1, "4 items are due for renewal within a week");
        assert_eq!(text(Lang::En, 1, 2).1, "1 item is due for renewal, 2 more within a week");
        assert_eq!(text(Lang::En, 2, 1).1, "2 items are due for renewal, 1 more within a week");
        assert_eq!(text(Lang::Tr, 1, 0), ("Yenileme hatırlatıcısı".to_owned(), "1 kaydın yenileme zamanı geldi".to_owned()));
        assert_eq!(text(Lang::Tr, 3, 0).1, "3 kaydın yenileme zamanı geldi");
        assert_eq!(text(Lang::Tr, 0, 4).1, "4 kaydın yenileme zamanı bir hafta içinde geliyor");
        assert_eq!(text(Lang::Tr, 2, 1).1, "2 kaydın yenileme zamanı geldi, 1 kaydın da bir hafta içinde geliyor");
    }

    #[test]
    fn renames_tags_and_applies_to_many() {
        use crate::vault::Vault;
        use keycove_crypto::{KdfParams, SecretBytes};
        let dir = tempfile::tempdir().unwrap();
        let (mut vault, _) =
            Vault::create_with(&dir.path().join("v"), &SecretBytes::from_slice(b"pw"), KdfParams::MINIMUM).unwrap();
        let ids = vault
            .add_many(vec![
                (tagged(&["Work/Servers", "Home"]), Details::default()),
                (tagged(&["Work", "Job"]), Details::default()),
                (tagged(&["Other"]), Details::default()),
            ])
            .unwrap();
        assert_eq!(rename_tag(&mut vault, "work", "Job").unwrap(), 2);
        assert_eq!(vault.entry(ids[0]).unwrap().overview.tags, vec!["Job/Servers", "Home"]);
        assert_eq!(vault.entry(ids[1]).unwrap().overview.tags, vec!["Job"]);
        assert_eq!(delete_tag(&mut vault, "Job").unwrap(), 2);
        assert_eq!(vault.entry(ids[0]).unwrap().overview.tags, vec!["Home"]);

        assert_eq!(apply(&mut vault, &ids, &Bulk::AddTag("Home".into())).unwrap(), 2);
        assert_eq!(apply(&mut vault, &ids, &Bulk::Archive(true)).unwrap(), 3);
        assert_eq!(apply(&mut vault, &ids, &Bulk::Archive(true)).unwrap(), 0);
        assert!(vault.entry(ids[2]).unwrap().overview.archived());
        assert_eq!(apply(&mut vault, &ids[..1], &Bulk::RemoveTag("home".into())).unwrap(), 1);
        assert!(vault.entry(ids[0]).unwrap().overview.tags.is_empty());
    }

    #[test]
    fn the_tree_carries_tag_icons_that_follow_renames() {
        use crate::vault::Vault;
        use keycove_crypto::{KdfParams, SecretBytes};
        let dir = tempfile::tempdir().unwrap();
        let (mut vault, _) =
            Vault::create_with(&dir.path().join("v"), &SecretBytes::from_slice(b"pw"), KdfParams::MINIMUM).unwrap();
        vault.add_many(vec![(tagged(&["Work/Servers", "Home"]), Details::default())]).unwrap();
        assert!(vault.set_tag_icon("WORK", Some("work")).unwrap());
        assert!(vault.set_tag_icon("work/servers", Some("server")).unwrap());
        let icons = |vault: &UnlockedVault| {
            vault_tag_tree(vault).into_iter().map(|node| (node.path, node.icon)).collect::<Vec<_>>()
        };
        let some = |icon: &str| Some(icon.to_owned());
        assert_eq!(
            icons(&vault),
            [("Home".into(), None), ("Work".into(), some("work")), ("Work/Servers".into(), some("server"))]
        );
        assert_eq!(crate::listing::vault_counts(&vault).tags[1].icon, some("work"));
        assert!(tag_tree(vault.entries().iter().map(|entry| &entry.overview)).iter().all(|node| node.icon.is_none()));

        rename_tag(&mut vault, "work", "Job").unwrap();
        assert_eq!(icons(&vault), [("Home".into(), None), ("Job".into(), some("work")), ("Job/Servers".into(), some("server"))]);
        assert_eq!(vault.tag_icon("work"), None);
        delete_tag(&mut vault, "Job/Servers").unwrap();
        assert_eq!(vault.tag_icons().into_iter().collect::<Vec<_>>(), [("job".to_owned(), "work".to_owned())]);
        assert!(TAG_ICONS.iter().all(|id| crate::vault::prefs::VaultPrefs::default().set_tag_icon("t", Some(id), 1)));
        assert_eq!(TAG_ICONS[0], "tag");
    }

    #[test]
    fn the_tree_carries_tag_colors_with_the_icons_and_they_follow_renames() {
        use crate::vault::Vault;
        use keycove_crypto::{KdfParams, SecretBytes};
        let dir = tempfile::tempdir().unwrap();
        let (mut vault, _) =
            Vault::create_with(&dir.path().join("v"), &SecretBytes::from_slice(b"pw"), KdfParams::MINIMUM).unwrap();
        vault.add_many(vec![(tagged(&["Work/Servers", "Home"]), Details::default())]).unwrap();
        assert!(vault.set_tag_icon("work", Some("work")).unwrap());
        assert!(vault.set_tag_color("WORK", Some("blue")).unwrap());
        assert!(vault.set_tag_color("work/servers", Some("green")).unwrap());
        assert!(!vault.set_tag_color("work", Some("blue")).unwrap(), "the same: nothing");
        assert!(!vault.set_tag_color("home", Some("chartreuse")).unwrap(), "an id this build doesn't know: nothing");
        assert!(!vault.set_tag_color("home", Some("Blue")).unwrap(), "ids are exact");
        let tree = |vault: &UnlockedVault| {
            vault_tag_tree(vault).into_iter().map(|node| (node.path, node.icon, node.color)).collect::<Vec<_>>()
        };
        let some = |id: &str| Some(id.to_owned());
        assert_eq!(tree(&vault), [
            ("Home".into(), None, None),
            ("Work".into(), some("work"), some("blue")),
            ("Work/Servers".into(), None, some("green"))
        ]);
        assert_eq!(crate::listing::vault_counts(&vault).tags[1].color, some("blue"));
        assert!(tag_tree(vault.entries().iter().map(|entry| &entry.overview)).iter().all(|node| node.color.is_none()));
        assert_eq!(vault.tag_color(" Work ").as_deref(), Some("blue"));

        rename_tag(&mut vault, "work", "Job").unwrap();
        assert_eq!(tree(&vault), [
            ("Home".into(), None, None),
            ("Job".into(), some("work"), some("blue")),
            ("Job/Servers".into(), None, some("green"))
        ]);
        assert_eq!(vault.tag_color("work"), None);
        delete_tag(&mut vault, "Job/Servers").unwrap();
        assert_eq!(vault.tag_colors().into_iter().collect::<Vec<_>>(), [("job".to_owned(), "blue".to_owned())]);
        assert!(vault.set_tag_color("job", None).unwrap());
        assert!(vault.tag_colors().is_empty() && vault.tag_icon("job").is_some(), "the icon stays");
        assert!(TAG_COLORS.iter().all(|color| crate::vault::prefs::VaultPrefs::default().set_tag_color("t", Some(color.id), 1)));
    }

    /// WCAG 2 contrast ratio of two `0xRRGGBB` colours.
    fn contrast(a: u32, b: u32) -> f64 {
        let luminance = |rgb: u32| {
            let channel = |shift: u32| {
                let c = f64::from((rgb >> shift) & 0xff) / 255.0;
                if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn tag_colors_read_well_on_both_themes() {
        assert!((contrast(0xffffff, 0x000000) - 21.0).abs() < 1e-9);
        for color in TAG_COLORS {
            // The backgrounds: the dark theme's and the light theme's, then their lighter glass.
            for (dark, background, least) in [(true, 0x14121c, 5.0), (false, 0xf4f3f8, 5.0), (true, 0x2a2638, 4.5), (false, 0xe6e4ee, 4.5)] {
                let ratio = contrast(color.value(dark), background);
                assert!(ratio >= least, "{} on #{background:06x}: {ratio:.2}:1", color.id);
            }
            assert!(color.dark <= 0xffffff && color.light <= 0xffffff);
            assert_eq!(tag_color(color.id, true), Some(color.dark));
            assert_eq!(tag_color(color.id, false), Some(color.light));
            assert!((1..=32).contains(&color.id.len()) && color.id.bytes().all(|byte| byte.is_ascii_lowercase()), "{}", color.id);
            // Every name has Turkish.
            assert_ne!(keycove_i18n::Lang::Tr.translate(color.english), color.english, "{}", color.english);
        }
        let mut ids: Vec<&str> = TAG_COLORS.iter().map(|color| color.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), TAG_COLORS.len(), "ids are unique");
        assert_eq!(tag_color("chartreuse", true), None);
    }

    #[test]
    fn made_tags_show_in_the_tree_and_follow_renames() {
        use crate::vault::Vault;
        use keycove_crypto::{KdfParams, SecretBytes};
        let dir = tempfile::tempdir().unwrap();
        let (mut vault, _) =
            Vault::create_with(&dir.path().join("v"), &SecretBytes::from_slice(b"pw"), KdfParams::MINIMUM).unwrap();
        let mut archived = tagged(&["Old"]);
        archived.set_archived(true);
        let ids = vault.add_many(vec![(tagged(&["Work/Mail"]), Details::default()), (archived, Details::default())]).unwrap();
        // Items carry it, or one under it: there already.
        assert!(!vault.create_tag("work").unwrap());
        assert!(!vault.create_tag("WORK/mail").unwrap());
        assert!(!vault.create_tag(" / ").unwrap());
        // Only an archived item has it: the tree doesn't show it, so it can be made.
        assert!(vault.create_tag("old").unwrap());
        assert!(vault.create_tag(" work / Servers ").unwrap());
        assert!(vault.create_tag("Travel/Visas").unwrap());
        assert!(!vault.create_tag("travel").unwrap());
        assert!(vault.set_tag_icon("travel/visas", Some("plane")).unwrap());
        let tree = |vault: &UnlockedVault| {
            vault_tag_tree(vault).into_iter().map(|node| (node.path, node.count, node.has_children, node.icon)).collect::<Vec<_>>()
        };
        let expected = vec![
            ("old".to_owned(), 0, false, None),
            ("Travel".to_owned(), 0, true, None),
            ("Travel/Visas".to_owned(), 0, false, Some("plane".to_owned())),
            ("work".to_owned(), 1, true, None),
            ("Work/Mail".to_owned(), 1, false, None),
            ("work/Servers".to_owned(), 0, false, None),
        ];
        assert_eq!(tree(&vault), expected, "made tags spell their levels first; a whole path keeps its first spelling");
        assert_eq!(crate::listing::vault_counts(&vault).tags, vault_tag_tree(&vault));
        // The item-only tree leaves them out.
        assert_eq!(tag_tree(vault.entries().iter().map(|entry| &entry.overview)).len(), 2);
        assert_eq!(vault_tags(&vault), ["old", "Travel/Visas", "Work/Mail", "work/Servers"]);

        // An item taking it and letting go again: the made tag stays.
        add_tag(&mut vault, &ids[..1], "Travel/Visas").unwrap();
        assert_eq!(tree(&vault)[1].1, 1);
        remove_tag(&mut vault, &ids[..1], "travel/visas").unwrap();
        assert_eq!(tree(&vault), expected);

        // Renaming one no item carries changes no item, but it moves, its icon too.
        assert_eq!(rename_tag(&mut vault, "Travel", "Trips").unwrap(), 0);
        assert_eq!(vault.made_tags(), ["old", "Trips/Visas", "work/Servers"]);
        assert_eq!(vault.tag_icon("trips/visas").as_deref(), Some("plane"));
        // Renaming a tag items carry moves the made ones under it along.
        assert_eq!(rename_tag(&mut vault, "Work", "Job").unwrap(), 1);
        assert_eq!(vault.made_tags(), ["Job/Servers", "old", "Trips/Visas"]);
        assert_eq!(tree(&vault).iter().map(|node| (node.0.as_str(), node.1)).collect::<Vec<_>>(), [
            ("Job", 1),
            ("Job/Mail", 1),
            ("Job/Servers", 0),
            ("old", 0),
            ("Trips", 0),
            ("Trips/Visas", 0)
        ]);
        // Deleting one no item carries: 0 items, gone all the same.
        assert_eq!(delete_tag(&mut vault, "trips").unwrap(), 0);
        assert_eq!(delete_tag(&mut vault, "Job").unwrap(), 1);
        assert_eq!(tree(&vault), [("old".to_owned(), 0, false, None)]);
    }

    #[test]
    fn sorting_a_site() {
        let login = |title: &str, user: &str, used: Option<i64>, updated: i64, favorite: bool| {
            let mut overview = Overview::new(crate::ItemKind::Login, title);
            overview.subtitle = user.into();
            overview.used_at = used;
            overview.updated_at = updated;
            overview.favorite = favorite;
            overview
        };
        let mut site = vec![
            login("İş", "zeynep", None, 50, false),
            login("is", "ali", Some(10), 1, true),
            login("Ana", "Ömer", Some(0), 30, true),
        ];
        let titles = |site: &[Overview]| site.iter().map(|o| o.subtitle.clone()).collect::<Vec<_>>();
        sort_site(&mut site, SiteSort::Name);
        assert_eq!(titles(&site), ["Ömer", "ali", "zeynep"]);
        sort_site(&mut site, SiteSort::Recent);
        assert_eq!(titles(&site), ["zeynep", "Ömer", "ali"]);
        sort_site(&mut site, SiteSort::Favorites);
        assert_eq!(titles(&site), ["Ömer", "ali", "zeynep"]);
        sort_site(&mut site, SiteSort::Username);
        assert_eq!(titles(&site), ["ali", "Ömer", "zeynep"]);
        assert_eq!(SiteSort::from_key("recent"), Some(SiteSort::Recent));
    }

    #[test]
    fn a_very_deep_or_long_tag_is_cut_off() {
        let deep = vec!["a"; 5000].join("/");
        assert_eq!(clean_tag(&deep).split('/').count(), TAG_LEVELS_MAX);
        assert_eq!(clean_tag(&"é".repeat(5000)).chars().count(), TAG_CHARS_MAX);
        assert_eq!(clean_tag(&clean_tag(&deep)), clean_tag(&deep));
        let mut overview = Overview::new(ItemKind::Login, "Deep");
        overview.tags = vec![deep];
        assert_eq!(tag_tree([&overview]).len(), TAG_LEVELS_MAX);
    }

    #[test]
    fn folded_tags_hide_what_is_under_them() {
        let items = [tagged(&["Work/Servers/Prod", "Home"]), tagged(&["work/Mail"]), tagged(&["Zeta"])];
        let tree = tag_tree(&items);
        let paths = |shown: Vec<&TagNode>| shown.into_iter().map(|node| node.path.clone()).collect::<Vec<_>>();
        assert_eq!(paths(shown_tags(&tree, &[] as &[&str])).len(), tree.len(), "starts open");
        assert_eq!(paths(shown_tags(&tree, &["WORK"])), ["Home", "Work", "Zeta"]);
        assert_eq!(paths(shown_tags(&tree, &["Work/Servers", "Gone"])), ["Home", "Work", "work/Mail", "Work/Servers", "Zeta"]);
        // A leaf "folded" hides nothing.
        assert_eq!(paths(shown_tags(&tree, &["Home"])).len(), tree.len());
    }

    #[test]
    fn tags_once_in_any_case_by_name() {
        let mut archived = tagged(&["Old"]);
        archived.set_archived(true);
        let items = [tagged(&["work", " İş "]), tagged(&["Work", "alpha"]), archived];
        assert_eq!(tags_of(&items), ["alpha", "İş", "work"]);
    }

    #[test]
    fn emptying_the_trash_counts_what_went() {
        use crate::vault::Vault;
        use keycove_crypto::{KdfParams, SecretBytes};
        let dir = tempfile::tempdir().unwrap();
        let (mut vault, _) = Vault::create_with(&dir.path().join("v"), &SecretBytes::from_slice(b"pw"), KdfParams::MINIMUM).unwrap();
        let kept = vault.add(tagged(&[]), &Details::default()).unwrap();
        let mut gone = tagged(&[]);
        gone.trashed = true;
        vault.add(gone.clone(), &Details::default()).unwrap();
        vault.add(gone, &Details::default()).unwrap();
        // Only what changes gets a new revision.
        let revision = vault.entry(kept).unwrap().revision;
        assert_eq!(apply(&mut vault, &[kept], &Bulk::Trash(false)).unwrap(), 0);
        assert_eq!(vault.entry(kept).unwrap().revision, revision);
        assert_eq!(vault.empty_trash().unwrap(), 2);
        assert_eq!(vault.entries().len(), 1);
        assert_eq!(vault.empty_trash().unwrap(), 0);
    }
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn folding_toggles_in_any_case() {
        let folded = toggle_folded::<&str>(&[], " Work / Servers ");
        assert_eq!(folded, ["Work/Servers"]);
        let folded = toggle_folded(&folded, "home");
        assert_eq!(folded, ["home", "Work/Servers"]);
        // The same tag in another case unfolds it.
        assert_eq!(toggle_folded(&folded, "WORK/servers"), ["home"]);
        // Repeats and blanks in a stored list are tidied.
        assert_eq!(toggle_folded(&["a", "A", ""], "b"), ["a", "b"]);
    }

    #[test]
    fn renaming_carries_the_tag_and_its_children() {
        let folded = ["Work", "Work/Servers", "Work/Servers/Old", "Workshop", "Home"];
        assert_eq!(rename_paths(&folded, "work", "Job"), ["Home", "Job", "Job/Servers", "Job/Servers/Old", "Workshop"]);
        assert_eq!(rename_paths(&folded, "Work/Servers", "Hosts"), ["Home", "Hosts", "Hosts/Old", "Work", "Workshop"]);
        // Moving under another tag, and a rename that meets a tag already folded: once.
        assert_eq!(rename_paths(&["A/B", "C/B"], "A", "C"), ["C/B"]);
        assert_eq!(drop_paths(&folded, "WORK"), ["Home", "Workshop"]);
        assert_eq!(moved_path("Other", "Work", "Job").as_deref(), Some("Other"));
        assert_eq!(moved_path("work/x", "Work", "").as_deref(), None);
        // A lowercase longer than the spelling ("İ" is two characters in lowercase) moves whole.
        assert_eq!(moved_path("İş/Sunucular", "i̇ş", "Job").as_deref(), Some("Job/Sunucular"));
    }

    #[test]
    fn tags_of_any_counts_trashed_and_archived_items() {
        let mut trashed = Overview::new(crate::ItemKind::Note, "a");
        trashed.tags = vec!["Old".into(), "b".into()];
        trashed.trashed = true;
        let mut archived = Overview::new(crate::ItemKind::Note, "b");
        archived.tags = vec!["B".into(), "Kept".into()];
        archived.set_archived(true);
        assert_eq!(tags_of_any([&trashed, &archived]), ["b", "Kept", "Old"]);
        assert!(tags_of([&trashed, &archived]).is_empty());
    }
}
