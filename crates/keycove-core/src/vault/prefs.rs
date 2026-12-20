//! Settings the vault keeps for all its devices besides the items, synced with them: the sites
//! never to offer saving a login for (see [`crate::capture`]), and the password generator's
//! history with how long it keeps a password ([`UnlockedVault::generator_history`]), and the
//! generator's templates ([`UnlockedVault::generator_templates`]), and the icons the person chose
//! for tags ([`UnlockedVault::tag_icons`]) and the colours of those icons
//! ([`UnlockedVault::tag_colors`]), and the tags made without items
//! ([`UnlockedVault::create_tag`]), and the Android apps Keycove stays out of
//! ([`UnlockedVault::excluded_apps`]), and the order the person put each tag's items in
//! ([`UnlockedVault::tag_order`]) and the Favorites list in ([`UnlockedVault::favorites_order`]).
//!
//! Stored sealed by the vault key in the vault file (`meta`, key `prefs`, JSON). Each entry
//! carries whether it is on and when that was set, so merging two devices' copies goes entry by
//! entry ([`VaultPrefs::merge`]): sites added on two devices both stay, and a removal stays
//! removed (its entry is kept, off) unless the site was added again later. The history goes the
//! same way, password by password: a removal beats the password, and both drop once older than
//! the history keeps them ([`VaultPrefs::prune_generated`]). Templates too, each as a whole: the
//! later change wins, a deletion at the same time; they never expire. Tag icons go tag by tag: the
//! later change wins, and a removal stays (an empty icon) for [`TAG_ICON_REMOVALS_KEPT_MS`]. Tag
//! colours go the same way, tag by tag, apart from the icons (a removal kept for
//! [`TAG_COLOR_REMOVALS_KEPT_MS`]). Tags
//! made without items ([`UnlockedVault::create_tag`]) go the same way, tag by tag, a deletion
//! kept for [`MADE_TAG_REMOVALS_KEPT_MS`]. Excluded apps go app by app, the three switches of an
//! app together: the later change wins, at the same time the removal, then the app excluding
//! less; a removal is kept for [`EXCLUDED_APP_REMOVALS_KEPT_MS`]. Tag orders go tag by tag, each
//! order as a whole: the later change wins, and a removal stays (an empty order) for
//! [`TAG_ORDER_REMOVALS_KEPT_MS`]. The Favorites list's order goes the same way, as one more
//! order (its removal, a single entry, is kept for good).
//!
//! A field added later (`tag_orders`, `tag_colors`…) is a map of its own at the top level, never a
//! new member inside an older field's entries: a build that doesn't know it keeps it in
//! [`VaultPrefs::other`], which it writes back unchanged and only takes in from another copy when
//! it has none yet ([`VaultPrefs::merge`]). So it never loses or garbles it; its copy may only lag
//! (a later change made elsewhere isn't taken in there, nor does a rename there carry it), and a
//! newer build merging that copy keeps its own later entries, entry by entry. A new member inside
//! [`TagIcon`] would be dropped instead: older builds read those entries into a struct of their own.
//!
//! In a snapshot it rides as one more entry of the file list, under an item id no item has
//! ([`SNAPSHOT_ITEM`]): builds from before skip files of an item the snapshot doesn't hold, so
//! they keep syncing with this one (they just don't carry the settings), and the snapshot format
//! stays version 4.

use super::{UnlockedVault, context};
use crate::settings::{GENERATOR_HISTORY_CHOICES, GENERATOR_HISTORY_HOURS, GENERATOR_HISTORY_MAX, choose};
use crate::generator::{self, PasswordRules};
use crate::organize;
use crate::{Error, ItemId, Result, SecretString};
use keycove_i18n::t;
use keycove_crypto::seal::{open, seal};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use zeroize::Zeroize;

/// The `meta` key the sealed settings are kept under.
const META_KEY: &str = "prefs";
/// The item id a snapshot carries them under: none is ever made (ids are random).
pub(super) const SNAPSHOT_ITEM: ItemId = ItemId::from_bytes([0; 16]);
/// Their file id in a snapshot.
pub(super) const SNAPSHOT_FILE: [u8; 16] = *b"keycove-prefs-01";

/// Whether an entry is on, and when that was set (Unix ms).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub on: bool,
    pub at: i64,
}

impl Mark {
    /// The later one wins; at the same time, off wins (so every device ends up alike).
    fn beats(&self, other: &Mark) -> bool {
        (self.at, !self.on) > (other.at, !other.on)
    }
}

/// A setting any device may change, and when it was set (Unix ms): the later one wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setting<T> {
    pub value: T,
    pub at: i64,
}

impl<T: Ord + Copy> Setting<T> {
    /// The later one wins; at the same time, the smaller value (so every device ends up alike).
    fn beats(&self, other: &Setting<T>) -> bool {
        (self.at, std::cmp::Reverse(self.value)) > (other.at, std::cmp::Reverse(other.value))
    }
}

/// A password the generator made that was copied or used, kept in the history. Without its
/// password it is a removal, kept for the merge until it expires.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Generated {
    /// `None`: removed (by hand, by clearing, by turning the history off, or past the cap).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// When it was made or last copied (Unix ms). A removal keeps the password's.
    pub at: i64,
    /// When it was removed (Unix ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_at: Option<i64>,
}

impl Generated {
    /// A removal beats a password; then the later one wins, then the later removal (and the
    /// password itself, so two copies always settle the same way on every device).
    fn beats(&self, other: &Generated) -> bool {
        let order = |entry: &Generated| (entry.password.is_none(), entry.at, entry.removed_at, entry.password.as_deref().map(str::to_owned));
        order(self) > order(other)
    }

    fn is_live(&self) -> bool {
        self.password.is_some()
    }

    /// Turns it into a removal, made at `now`.
    fn remove(&mut self, now: i64) {
        if let Some(mut password) = self.password.take() {
            password.zeroize();
        }
        self.removed_at = Some(now);
    }

    /// The last thing that happened to it: what its expiry counts from.
    fn last_at(&self) -> i64 {
        self.removed_at.map_or(self.at, |removed_at| removed_at.max(self.at))
    }
}

impl Drop for Generated {
    fn drop(&mut self) {
        if let Some(password) = &mut self.password {
            password.zeroize();
        }
    }
}

impl std::fmt::Debug for Generated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Generated")
            .field("password", &self.password.as_ref().map(|_| "[REDACTED]"))
            .field("at", &self.at)
            .field("removed_at", &self.removed_at)
            .finish()
    }
}

/// One password of the generator's history, as [`UnlockedVault::generator_history`] lists it.
#[derive(Debug, PartialEq, Eq)]
pub struct GeneratedEntry {
    /// Its id in the history (32 hex digits), for [`UnlockedVault::forget_generated`].
    pub id: String,
    pub password: SecretString,
    /// When it was made or last copied (Unix ms).
    pub at: i64,
}

const HOUR_MS: i64 = 3_600_000;

/// The most templates the vault keeps.
pub const GENERATOR_TEMPLATES_MAX: usize = 50;

/// A template's generator settings as the vault keeps them: the symbols as characters (not a
/// mask), so they survive a change to the symbol set. Missing fields take the defaults.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(default)]
pub struct TemplateRules {
    pub length: usize,
    pub lowercase: bool,
    pub uppercase: bool,
    pub digits: bool,
    pub symbols: bool,
    pub symbol_chars: String,
    pub avoid_ambiguous: bool,
}

impl Default for TemplateRules {
    fn default() -> Self {
        Self::from(PasswordRules::default())
    }
}

impl From<PasswordRules> for TemplateRules {
    fn from(rules: PasswordRules) -> Self {
        let rules = rules.normalized();
        TemplateRules {
            length: rules.length,
            lowercase: rules.lowercase,
            uppercase: rules.uppercase,
            digits: rules.digits,
            symbols: rules.symbols,
            symbol_chars: generator::symbol_chars(rules.symbol_mask),
            avoid_ambiguous: rules.avoid_ambiguous,
        }
    }
}

impl TemplateRules {
    /// The generator's rules, [`PasswordRules::normalized`].
    pub fn rules(&self) -> PasswordRules {
        PasswordRules {
            length: self.length,
            lowercase: self.lowercase,
            uppercase: self.uppercase,
            digits: self.digits,
            symbols: self.symbols,
            symbol_mask: generator::symbol_mask(&self.symbol_chars),
            avoid_ambiguous: self.avoid_ambiguous,
        }
        .normalized()
    }
}

/// Whether two sets of rules make the same passwords: alike once normalized, the symbols
/// compared as a set (in any order), and ignored when symbols are off.
pub fn same_rules(a: &PasswordRules, b: &PasswordRules) -> bool {
    let (mut a, mut b) = (a.normalized(), b.normalized());
    if !a.symbols && !b.symbols {
        (a.symbol_mask, b.symbol_mask) = (0, 0);
    }
    a == b
}

/// A named set of generator settings the person saved, synced with the vault. A deleted one
/// stays, `removed`, so the deletion wins the merge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Template {
    pub name: String,
    pub rules: TemplateRules,
    /// When it was saved, renamed or deleted (Unix ms).
    pub at: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
}

impl Template {
    /// The later one wins; at the same time a deletion, then the rest decides (so two copies
    /// always settle the same way on every device).
    fn beats(&self, other: &Template) -> bool {
        (self.at, self.removed, &self.name, &self.rules) > (other.at, other.removed, &other.name, &other.rules)
    }
}

/// One of the generator's templates, as [`UnlockedVault::generator_templates`] lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratorTemplate {
    /// Its id (32 hex digits).
    pub id: String,
    pub name: String,
    /// Normalized.
    pub rules: PasswordRules,
}

/// A template's name as kept: trimmed.
fn template_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::InvalidRules(t("a template needs a name")));
    }
    Ok(name)
}

/// The most tags with an icon the vault keeps.
pub const TAG_ICONS_MAX: usize = 500;

/// How long a removed tag icon is kept for the merge (90 days): an edit drops older removals.
pub const TAG_ICON_REMOVALS_KEPT_MS: i64 = 90 * 24 * HOUR_MS;

/// The icon the person chose for a tag (an id of [`organize::TAG_ICONS`], or one a newer build
/// knows), and when it was set (Unix ms). An empty icon is a removal kept for the merge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagIcon {
    pub icon: String,
    pub at: i64,
}

impl TagIcon {
    /// The later one wins; at the same time the larger icon (a removal, empty, loses), so two
    /// copies always settle the same way on every device.
    fn beats(&self, other: &TagIcon) -> bool {
        (self.at, &self.icon) > (other.at, &other.icon)
    }

    fn is_live(&self) -> bool {
        !self.icon.is_empty()
    }
}

/// Whether `icon` can be an icon id: 1 to 32 of `a-z`, `0-9`, `_`, `-`. Ids the apps don't know
/// (from a newer build) are kept; they show the default tag glyph.
fn is_icon_id(icon: &str) -> bool {
    (1..=32).contains(&icon.len()) && icon.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-')
}

/// The most tags with a colour the vault keeps.
pub const TAG_COLORS_MAX: usize = 500;

/// How long a removed tag colour is kept for the merge (90 days): an edit drops older removals.
pub const TAG_COLOR_REMOVALS_KEPT_MS: i64 = 90 * 24 * HOUR_MS;

/// The colour the person chose for a tag's icon (an id of [`organize::TAG_COLORS`], or one a newer
/// build knows), and when it was set (Unix ms). An empty colour is a removal kept for the merge.
/// Kept apart from [`TagIcon`] (see the module's notes), so the two change and merge on their own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagColorChoice {
    pub color: String,
    pub at: i64,
}

impl TagColorChoice {
    /// The later one wins; at the same time the larger id (a removal, empty, loses), so two
    /// copies always settle the same way on every device.
    fn beats(&self, other: &TagColorChoice) -> bool {
        (self.at, &self.color) > (other.at, &other.color)
    }

    fn is_live(&self) -> bool {
        !self.color.is_empty()
    }
}

/// The most tags made without items ([`UnlockedVault::create_tag`]) the vault keeps.
pub const MADE_TAGS_MAX: usize = 500;

/// How long a deleted made tag is kept for the merge (90 days): an edit drops older deletions.
pub const MADE_TAG_REMOVALS_KEPT_MS: i64 = 90 * 24 * HOUR_MS;

/// A tag the person made on its own ([`UnlockedVault::create_tag`]): it shows in the tag tree
/// whether or not items carry it, until it is deleted. A deleted one stays, `removed` (its path
/// emptied), so the deletion wins the merge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeTag {
    /// The path as spelled ([`organize::clean_tag`]): `Work/Servers`.
    pub path: String,
    /// When it was made, renamed or deleted (Unix ms).
    pub at: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
}

impl MadeTag {
    /// The later one wins; at the same time the tag beats a deletion (as with tag icons), then
    /// the larger spelling, so two copies always settle the same way on every device.
    fn beats(&self, other: &MadeTag) -> bool {
        (self.at, !self.removed, &self.path) > (other.at, !other.removed, &other.path)
    }

    fn is_live(&self) -> bool {
        !self.removed
    }
}

/// The most tags with a custom order the vault keeps.
pub const TAG_ORDERS_MAX: usize = 500;

/// The most items one tag's custom order keeps (the rest of the tag's items list after them).
pub const TAG_ORDER_IDS_MAX: usize = 5000;

/// How long a removed tag order is kept for the merge (90 days): an edit drops older removals.
pub const TAG_ORDER_REMOVALS_KEPT_MS: i64 = 90 * 24 * HOUR_MS;

/// The order the person put a tag's items in ([`UnlockedVault::set_tag_order`]): item ids (32
/// lowercase hex digits each), first shown first, and when it was set (Unix ms). An empty order
/// is a removal kept for the merge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagOrder {
    #[serde(default)]
    pub ids: Vec<String>,
    pub at: i64,
}

impl TagOrder {
    /// The later one wins; at the same time the larger order (a removal, empty, loses), so two
    /// copies always settle the same way on every device.
    fn beats(&self, other: &TagOrder) -> bool {
        (self.at, &self.ids) > (other.at, &other.ids)
    }

    fn is_live(&self) -> bool {
        !self.ids.is_empty()
    }

    /// `ids` as an order keeps them: each once, the first [`TAG_ORDER_IDS_MAX`].
    fn kept_ids(ids: &[ItemId]) -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        ids.iter().filter(|id| seen.insert(**id)).take(TAG_ORDER_IDS_MAX).map(ItemId::to_string).collect()
    }

    /// Its ids that can be item ids, each once, in order.
    fn item_ids(&self) -> Vec<ItemId> {
        let mut seen = std::collections::HashSet::new();
        self.ids
            .iter()
            .filter_map(|id| super::files::parse_id(id).map(ItemId::from_bytes))
            .filter(|id| seen.insert(*id))
            .collect()
    }
}

/// The most apps the vault keeps excluded.
pub const EXCLUDED_APPS_MAX: usize = 300;

/// How long a removed excluded app is kept for the merge (90 days): an edit drops older removals.
pub const EXCLUDED_APP_REMOVALS_KEPT_MS: i64 = 90 * 24 * HOUR_MS;

/// An Android app Keycove stays out of ([`UnlockedVault::set_excluded_app`]), each part on its
/// own: `save` (no offer to save a new login there; a changed password of a saved one is still
/// offered, as on a never-save site), `bubble` (no floating button), `fill` (no autofill
/// suggestions). One with all three off counts as removed. A removed one stays, `removed`, so the
/// removal wins the merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExcludedApp {
    #[serde(default)]
    pub save: bool,
    #[serde(default)]
    pub bubble: bool,
    #[serde(default)]
    pub fill: bool,
    /// When it was added, changed or removed (Unix ms).
    pub at: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
}

impl ExcludedApp {
    /// The later one wins; at the same time the removal, then the one that excludes less (each
    /// part off beats it on), so two copies always settle the same way on every device.
    fn beats(&self, other: &ExcludedApp) -> bool {
        let order = |app: &ExcludedApp| (app.at, app.removed, !app.save, !app.bubble, !app.fill);
        order(self) > order(other)
    }

    /// Not removed, and something excluded.
    pub fn is_live(&self) -> bool {
        !self.removed && (self.save || self.bubble || self.fill)
    }
}

/// An app's package as the excluded apps are keyed: trimmed, lowercase; empty when it can't be
/// one (1 to 255 of `a-z`, `0-9`, `.`, `_`).
pub fn app_key(package: &str) -> String {
    let key = package.trim().to_lowercase();
    let fits = (1..=255).contains(&key.len()) && key.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'.' || byte == b'_');
    if fits { key } else { String::new() }
}

/// What the vault keeps for its devices.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VaultPrefs {
    /// Never-save sites (registrable domains, lowercase) and their marks; off ones are removals
    /// kept for the merge.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub never_save: BTreeMap<String, Mark>,
    /// The password generator's history, by random id (32 hex digits); entries without a
    /// password are removals kept for the merge.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub generated: BTreeMap<String, Generated>,
    /// Hours the history keeps a password; 0 = off. Unset: [`GENERATOR_HISTORY_HOURS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_hours: Option<Setting<u32>>,
    /// The generator's templates, by random id (32 hex digits); removed ones are deletions kept
    /// for the merge.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub templates: BTreeMap<String, Template>,
    /// Icons of tags, by the tag's path as compared ([`organize::tag_key`]: cleaned, lowercase);
    /// a path's icon is its own (the tags under it don't take it). Empty icons are removals kept
    /// for the merge.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tag_icons: BTreeMap<String, TagIcon>,
    /// Colours of the tags' icons, by the tag's path as compared ([`organize::tag_key`]); a path's
    /// colour is its own (the tags under it don't take it). Empty colours are removals kept for
    /// the merge.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tag_colors: BTreeMap<String, TagColorChoice>,
    /// Tags made on their own, without items, by path as compared ([`organize::tag_key`]); removed
    /// ones are deletions kept for the merge.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub made_tags: BTreeMap<String, MadeTag>,
    /// Android apps Keycove stays out of, by package ([`app_key`]: lowercase); removed ones (and
    /// ones with nothing excluded) are removals kept for the merge.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub excluded_apps: BTreeMap<String, ExcludedApp>,
    /// The custom order of tags' items, by the tag's path as compared ([`organize::tag_key`]); a
    /// path's order is its own (the tags under it don't take it). Empty orders are removals kept
    /// for the merge.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tag_orders: BTreeMap<String, TagOrder>,
    /// The custom order of the Favorites list, kept and merged as one tag's order is (the later
    /// one wins as a whole). Its own field rather than a key of `tag_orders`, so no tag path can
    /// ever be taken for it and renaming or counting tags never touches it. An empty order is a
    /// removal, kept for the merge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorites_order: Option<TagOrder>,
    /// What a newer build keeps here, written back as it was.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

impl VaultPrefs {
    /// Takes in another device's copy, entry by entry. Returns whether anything changed here.
    /// The history is not pruned here: callers prune afterwards ([`VaultPrefs::prune_generated`]),
    /// so the merge itself stays the same whichever way round and however often it runs.
    pub fn merge(&mut self, other: &VaultPrefs) -> bool {
        let mut changed = false;
        for (site, mark) in &other.never_save {
            match self.never_save.get(site) {
                Some(have) if !mark.beats(have) => {}
                _ => {
                    self.never_save.insert(site.clone(), *mark);
                    changed = true;
                }
            }
        }
        for (id, entry) in &other.generated {
            match self.generated.get(id) {
                Some(have) if !entry.beats(have) => {}
                _ => {
                    self.generated.insert(id.clone(), entry.clone());
                    changed = true;
                }
            }
        }
        for (id, template) in &other.templates {
            match self.templates.get(id) {
                Some(have) if !template.beats(have) => {}
                _ => {
                    self.templates.insert(id.clone(), template.clone());
                    changed = true;
                }
            }
        }
        for (path, icon) in &other.tag_icons {
            match self.tag_icons.get(path) {
                Some(have) if !icon.beats(have) => {}
                _ => {
                    self.tag_icons.insert(path.clone(), icon.clone());
                    changed = true;
                }
            }
        }
        for (path, color) in &other.tag_colors {
            match self.tag_colors.get(path) {
                Some(have) if !color.beats(have) => {}
                _ => {
                    self.tag_colors.insert(path.clone(), color.clone());
                    changed = true;
                }
            }
        }
        for (path, tag) in &other.made_tags {
            match self.made_tags.get(path) {
                Some(have) if !tag.beats(have) => {}
                _ => {
                    self.made_tags.insert(path.clone(), tag.clone());
                    changed = true;
                }
            }
        }
        for (path, order) in &other.tag_orders {
            match self.tag_orders.get(path) {
                Some(have) if !order.beats(have) => {}
                _ => {
                    self.tag_orders.insert(path.clone(), order.clone());
                    changed = true;
                }
            }
        }
        if let Some(theirs) = &other.favorites_order {
            match &self.favorites_order {
                Some(ours) if !theirs.beats(ours) => {}
                _ => {
                    self.favorites_order = Some(theirs.clone());
                    changed = true;
                }
            }
        }
        for (package, app) in &other.excluded_apps {
            match self.excluded_apps.get(package) {
                Some(have) if !app.beats(have) => {}
                _ => {
                    self.excluded_apps.insert(package.clone(), *app);
                    changed = true;
                }
            }
        }
        if let Some(theirs) = other.history_hours {
            match self.history_hours {
                Some(ours) if !theirs.beats(&ours) => {}
                _ => {
                    self.history_hours = Some(theirs);
                    changed = true;
                }
            }
        }
        for (key, value) in &other.other {
            if !self.other.contains_key(key) {
                self.other.insert(key.clone(), value.clone());
                changed = true;
            }
        }
        changed
    }

    /// Sets a site on or off, now (later than what it had, should the clock lag). Returns
    /// whether it changed.
    pub fn set_never_save(&mut self, site: &str, on: bool) -> bool {
        if site.is_empty() {
            return false;
        }
        let had = self.never_save.get(site).copied();
        if had.is_some_and(|had| had.on == on) || (had.is_none() && !on) {
            return false;
        }
        let at = crate::now_ms().max(had.map_or(0, |had| had.at + 1));
        self.never_save.insert(site.to_owned(), Mark { on, at });
        true
    }

    /// The sites that are on, sorted.
    pub fn never_save_sites(&self) -> Vec<String> {
        self.never_save.iter().filter(|(_, mark)| mark.on).map(|(site, _)| site.clone()).collect()
    }

    /// Hours the generator's history keeps a password, one of
    /// [`GENERATOR_HISTORY_CHOICES`]; 0 = off.
    pub fn history_hours(&self) -> u32 {
        let hours = self.history_hours.map_or(GENERATOR_HISTORY_HOURS, |setting| setting.value);
        choose(hours, &GENERATOR_HISTORY_CHOICES, GENERATOR_HISTORY_HOURS)
    }

    /// Sets how long the history keeps a password (snapped to a choice), now; 0 turns it off and
    /// removes every password in it. Returns whether anything changed.
    pub fn set_history_hours(&mut self, hours: u32, now: i64) -> bool {
        let hours = choose(hours, &GENERATOR_HISTORY_CHOICES, GENERATOR_HISTORY_HOURS);
        let mut changed = false;
        if self.history_hours.map(|setting| setting.value) != Some(hours) {
            let at = now.max(self.history_hours.map_or(0, |setting| setting.at + 1));
            self.history_hours = Some(Setting { value: hours, at });
            changed = true;
        }
        let pruned = self.prune_generated(now);
        changed || pruned
    }

    /// The history's passwords that are still kept at `now`, newest first: `(id, password, at)`.
    pub fn generated_history(&self, now: i64) -> Vec<(&str, &str, i64)> {
        let hours = self.history_hours();
        if hours == 0 {
            return Vec::new();
        }
        let horizon = now.saturating_sub(i64::from(hours) * HOUR_MS);
        let mut live: Vec<(&str, &str, i64)> = self
            .generated
            .iter()
            .filter(|(_, entry)| entry.at >= horizon)
            .filter_map(|(id, entry)| entry.password.as_deref().map(|password| (id.as_str(), password, entry.at)))
            .collect();
        live.sort_by(|a, b| (b.2, b.0).cmp(&(a.2, a.0)));
        live.truncate(GENERATOR_HISTORY_MAX);
        live
    }

    /// Puts a password the generator made into the history under the new id `id`, at `now`. The
    /// same password as the newest one only moves that one to now. Nothing when the history is off
    /// or the password empty. Returns whether anything changed.
    pub fn remember_generated(&mut self, id: String, password: &str, now: i64) -> bool {
        if password.is_empty() || self.history_hours() == 0 {
            return false;
        }
        self.prune_generated(now);
        let newest = self.generated_history(now).first().map(|(id, newest, at)| ((*id).to_owned(), *newest == password, *at));
        match newest {
            Some((newest, true, at)) => {
                if let Some(entry) = self.generated.get_mut(&newest) {
                    entry.at = now.max(at + 1);
                }
            }
            _ => {
                self.generated.insert(id, Generated { password: Some(password.to_owned()), at: now, removed_at: None });
            }
        }
        self.prune_generated(now);
        true
    }

    /// Removes one password from the history. Returns whether anything changed.
    pub fn forget_generated(&mut self, id: &str, now: i64) -> bool {
        let pruned = self.prune_generated(now);
        match self.generated.get_mut(id) {
            Some(entry) if entry.is_live() => {
                entry.remove(now);
                true
            }
            _ => pruned,
        }
    }

    /// Removes every password from the history. Returns whether anything changed.
    pub fn clear_generated(&mut self, now: i64) -> bool {
        let mut changed = self.prune_generated(now);
        for entry in self.generated.values_mut().filter(|entry| entry.is_live()) {
            entry.remove(now);
            changed = true;
        }
        changed
    }

    /// Drops what the history no longer keeps at `now`: passwords older than its hours, and
    /// removals whose last change is (a password they could still beat has expired too). Off:
    /// every password is removed, and the removals stay as long as the longest choice would keep
    /// a password, so a device that hasn't heard yet can't bring one back. Past
    /// [`GENERATOR_HISTORY_MAX`] the oldest passwords are removed. Returns whether anything
    /// changed.
    pub fn prune_generated(&mut self, now: i64) -> bool {
        let hours = self.history_hours();
        let mut changed = false;
        if hours == 0 {
            for entry in self.generated.values_mut().filter(|entry| entry.is_live()) {
                entry.remove(now);
                changed = true;
            }
        }
        let keep = if hours == 0 { GENERATOR_HISTORY_CHOICES.iter().copied().max().unwrap_or(GENERATOR_HISTORY_HOURS) } else { hours };
        let horizon = now.saturating_sub(i64::from(keep) * HOUR_MS);
        let before = self.generated.len();
        self.generated.retain(|_, entry| if entry.is_live() { entry.at >= horizon } else { entry.last_at() >= horizon });
        changed |= self.generated.len() != before;
        let mut live: Vec<(i64, String)> = self.generated.iter().filter(|(_, entry)| entry.is_live()).map(|(id, entry)| (entry.at, id.clone())).collect();
        if live.len() > GENERATOR_HISTORY_MAX {
            live.sort_unstable_by(|a, b| b.cmp(a));
            for (_, id) in &live[GENERATOR_HISTORY_MAX..] {
                if let Some(entry) = self.generated.get_mut(id) {
                    entry.remove(now);
                }
            }
            changed = true;
        }
        changed
    }
}

impl VaultPrefs {
    /// The templates not deleted, sorted by name (any case), then id.
    pub fn generator_templates(&self) -> Vec<GeneratorTemplate> {
        let mut out: Vec<GeneratorTemplate> = self
            .templates
            .iter()
            .filter(|(_, template)| !template.removed)
            .map(|(id, template)| GeneratorTemplate { id: id.clone(), name: template.name.clone(), rules: template.rules.rules() })
            .collect();
        out.sort_by(|a, b| (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id)));
        out
    }

    /// The live template named `name` (trimmed, any case), but `except`.
    fn template_named(&self, name: &str, except: Option<&str>) -> Option<String> {
        let name = name.to_lowercase();
        self.templates
            .iter()
            .filter(|(id, template)| !template.removed && Some(id.as_str()) != except)
            .find(|(_, template)| template.name.to_lowercase() == name)
            .map(|(id, _)| id.clone())
    }

    /// Saves `rules` as a template called `name` (trimmed; not empty), at `now`: over the
    /// template of that name (any case) when there is one, else as a new one with id `id`. Fails
    /// for an empty name, or a new template past [`GENERATOR_TEMPLATES_MAX`]. Returns the
    /// template's id and whether anything changed.
    pub fn save_template(&mut self, id: String, name: &str, rules: &PasswordRules, now: i64) -> Result<(String, bool)> {
        let name = template_name(name)?;
        let rules = TemplateRules::from(*rules);
        if let Some(existing) = self.template_named(name, None) {
            let template = self.templates.get_mut(&existing).expect("found above");
            if template.name == name && template.rules == rules {
                return Ok((existing, false));
            }
            template.at = now.max(template.at + 1);
            template.name = name.to_owned();
            template.rules = rules;
            return Ok((existing, true));
        }
        if self.templates.values().filter(|template| !template.removed).count() >= GENERATOR_TEMPLATES_MAX {
            return Err(Error::InvalidRules(t("there can be at most 50 templates")));
        }
        self.templates.insert(id.clone(), Template { name: name.to_owned(), rules, at: now, removed: false });
        Ok((id, true))
    }

    /// Renames template `id` (trimmed; not empty), at `now`. Fails for an empty name or one
    /// another template has (any case). Returns whether it changed (false for an unknown id).
    pub fn rename_template(&mut self, id: &str, name: &str, now: i64) -> Result<bool> {
        let name = template_name(name)?;
        if !self.templates.get(id).is_some_and(|template| !template.removed) {
            return Ok(false);
        }
        if self.template_named(name, Some(id)).is_some() {
            return Err(Error::InvalidRules(t("a template with this name already exists")));
        }
        let template = self.templates.get_mut(id).expect("checked above");
        if template.name == name {
            return Ok(false);
        }
        template.at = now.max(template.at + 1);
        template.name = name.to_owned();
        Ok(true)
    }

    /// Deletes template `id`, at `now` (a deletion kept for the merge). Returns whether it was
    /// there.
    pub fn delete_template(&mut self, id: &str, now: i64) -> bool {
        match self.templates.get_mut(id) {
            Some(template) if !template.removed => {
                *template = Template { name: String::new(), rules: TemplateRules::default(), at: now.max(template.at + 1), removed: true };
                true
            }
            _ => false,
        }
    }

    /// The first template (by name) that makes the same passwords as `rules` ([`same_rules`]):
    /// the one the generator shows as chosen.
    pub fn template_matching(&self, rules: &PasswordRules) -> Option<String> {
        self.generator_templates().into_iter().find(|template| same_rules(&template.rules, rules)).map(|template| template.id)
    }
}

impl VaultPrefs {
    /// The icon of the tag `path` (any case, any spacing); `None` when it has none.
    pub fn tag_icon(&self, path: &str) -> Option<&str> {
        self.tag_icons.get(&organize::tag_key(path)).filter(|icon| icon.is_live()).map(|icon| icon.icon.as_str())
    }

    /// Every tag icon: tag path as compared ([`organize::tag_key`]) → icon id.
    pub fn tag_icon_map(&self) -> BTreeMap<String, String> {
        self.tag_icons.iter().filter(|(_, icon)| icon.is_live()).map(|(path, icon)| (path.clone(), icon.icon.clone())).collect()
    }

    /// Sets the tag `path`'s icon (`None` or empty: back to the default), at `now`. Nothing for an
    /// empty path, an id that can't be one (see [`organize::TAG_ICONS`]) or a new tag past
    /// [`TAG_ICONS_MAX`]. Drops removals older than [`TAG_ICON_REMOVALS_KEPT_MS`]. Returns
    /// whether anything changed.
    pub fn set_tag_icon(&mut self, path: &str, icon: Option<&str>, now: i64) -> bool {
        let pruned = self.prune_tag_icons(now);
        let key = organize::tag_key(path);
        let icon = icon.map_or("", str::trim);
        if key.is_empty() || !(icon.is_empty() || is_icon_id(icon)) {
            return pruned;
        }
        let had = self.tag_icons.get(&key);
        if had.map_or("", |had| had.icon.as_str()) == icon {
            return pruned;
        }
        let adding = !had.is_some_and(TagIcon::is_live);
        if adding && self.tag_icons.values().filter(|icon| icon.is_live()).count() >= TAG_ICONS_MAX {
            return pruned;
        }
        let at = now.max(had.map_or(0, |had| had.at + 1));
        self.tag_icons.insert(key, TagIcon { icon: icon.to_owned(), at });
        true
    }

    /// Moves the icons along when the tag `from` is renamed to `to` ([`organize::rename_tag`]):
    /// `from`'s and those of the tags under it go to their new paths ([`organize::moved_path`]);
    /// renamed to nothing ([`organize::delete_tag`]) they are removed. A new path that has an
    /// icon already keeps its own. At `now`; returns whether anything changed.
    pub fn move_tag_icons(&mut self, from: &str, to: &str, now: i64) -> bool {
        let pruned = self.prune_tag_icons(now);
        let from = organize::clean_tag(from);
        if from.is_empty() {
            return pruned;
        }
        let moves: Vec<(String, String, Option<String>)> = self
            .tag_icons
            .iter()
            .filter(|(path, icon)| icon.is_live() && organize::tag_within(path, &from))
            .map(|(path, icon)| (path.clone(), icon.icon.clone(), organize::moved_path(path, &from, to).map(|moved| organize::tag_key(&moved))))
            // Only the case changed: it stays where it is.
            .filter(|(path, _, moved)| moved.as_ref() != Some(path))
            .collect();
        if moves.is_empty() {
            return pruned;
        }
        let set = |icons: &mut BTreeMap<String, TagIcon>, path: &str, icon: String| {
            let at = now.max(icons.get(path).map_or(0, |had| had.at + 1));
            icons.insert(path.to_owned(), TagIcon { icon, at });
        };
        // Every old path first, so one moving onto another's old path (`A` → `A/B`) still lands.
        for (path, _, _) in &moves {
            set(&mut self.tag_icons, path, String::new());
        }
        for (_, icon, moved) in moves {
            if let Some(moved) = moved.filter(|moved| !self.tag_icons.get(moved).is_some_and(TagIcon::is_live)) {
                set(&mut self.tag_icons, &moved, icon);
            }
        }
        true
    }

    /// Drops tag icon removals older than [`TAG_ICON_REMOVALS_KEPT_MS`] at `now`. Returns whether
    /// any went.
    fn prune_tag_icons(&mut self, now: i64) -> bool {
        let horizon = now.saturating_sub(TAG_ICON_REMOVALS_KEPT_MS);
        let before = self.tag_icons.len();
        self.tag_icons.retain(|_, icon| icon.is_live() || icon.at >= horizon);
        self.tag_icons.len() != before
    }
}

impl VaultPrefs {
    /// The colour of the tag `path`'s icon (any case, any spacing): an id of
    /// [`organize::TAG_COLORS`]. `None` when it has none, or only one this build doesn't know
    /// (from a newer build: kept and synced, but drawn as no colour here).
    pub fn tag_color(&self, path: &str) -> Option<&str> {
        self.tag_colors
            .get(&organize::tag_key(path))
            .filter(|color| color.is_live() && organize::tag_color_of(&color.color).is_some())
            .map(|color| color.color.as_str())
    }

    /// Every tag colour this build knows: tag path as compared ([`organize::tag_key`]) → colour id.
    pub fn tag_color_map(&self) -> BTreeMap<String, String> {
        self.tag_colors
            .iter()
            .filter(|(_, color)| color.is_live() && organize::tag_color_of(&color.color).is_some())
            .map(|(path, color)| (path.clone(), color.color.clone()))
            .collect()
    }

    /// Sets the colour of the tag `path`'s icon (`None` or empty: back to its usual colour), at
    /// `now`. Nothing for an empty path, an id not in [`organize::TAG_COLORS`] (exact, lowercase)
    /// or a new tag past [`TAG_COLORS_MAX`]. Drops removals older than
    /// [`TAG_COLOR_REMOVALS_KEPT_MS`]. Returns whether anything changed.
    pub fn set_tag_color(&mut self, path: &str, color: Option<&str>, now: i64) -> bool {
        let pruned = self.prune_tag_colors(now);
        let key = organize::tag_key(path);
        let color = color.map_or("", str::trim);
        if key.is_empty() || !(color.is_empty() || organize::tag_color_of(color).is_some()) {
            return pruned;
        }
        let had = self.tag_colors.get(&key);
        if had.map_or("", |had| had.color.as_str()) == color {
            return pruned;
        }
        let adding = !had.is_some_and(TagColorChoice::is_live);
        if adding && self.tag_colors.values().filter(|color| color.is_live()).count() >= TAG_COLORS_MAX {
            return pruned;
        }
        let at = now.max(had.map_or(0, |had| had.at + 1));
        self.tag_colors.insert(key, TagColorChoice { color: color.to_owned(), at });
        true
    }

    /// Moves the colours along when the tag `from` is renamed to `to` ([`organize::rename_tag`]),
    /// as [`VaultPrefs::move_tag_icons`] does the icons: `from`'s and those of the tags under it go
    /// to their new paths; renamed to nothing ([`organize::delete_tag`]) they are removed. A new
    /// path that has a colour already keeps its own. At `now`; returns whether anything changed.
    pub fn move_tag_colors(&mut self, from: &str, to: &str, now: i64) -> bool {
        let pruned = self.prune_tag_colors(now);
        let from = organize::clean_tag(from);
        if from.is_empty() {
            return pruned;
        }
        let moves: Vec<(String, String, Option<String>)> = self
            .tag_colors
            .iter()
            .filter(|(path, color)| color.is_live() && organize::tag_within(path, &from))
            .map(|(path, color)| (path.clone(), color.color.clone(), organize::moved_path(path, &from, to).map(|moved| organize::tag_key(&moved))))
            // Only the case changed: it stays where it is.
            .filter(|(path, _, moved)| moved.as_ref() != Some(path))
            .collect();
        if moves.is_empty() {
            return pruned;
        }
        let set = |colors: &mut BTreeMap<String, TagColorChoice>, path: &str, color: String| {
            let at = now.max(colors.get(path).map_or(0, |had| had.at + 1));
            colors.insert(path.to_owned(), TagColorChoice { color, at });
        };
        // Every old path first, so one moving onto another's old path (`A` → `A/B`) still lands.
        for (path, _, _) in &moves {
            set(&mut self.tag_colors, path, String::new());
        }
        for (_, color, moved) in moves {
            if let Some(moved) = moved.filter(|moved| !self.tag_colors.get(moved).is_some_and(TagColorChoice::is_live)) {
                set(&mut self.tag_colors, &moved, color);
            }
        }
        true
    }

    /// Drops tag colour removals older than [`TAG_COLOR_REMOVALS_KEPT_MS`] at `now`. Returns
    /// whether any went.
    fn prune_tag_colors(&mut self, now: i64) -> bool {
        let horizon = now.saturating_sub(TAG_COLOR_REMOVALS_KEPT_MS);
        let before = self.tag_colors.len();
        self.tag_colors.retain(|_, color| color.is_live() || color.at >= horizon);
        self.tag_colors.len() != before
    }
}

impl VaultPrefs {
    /// The tags made without items that are not deleted, as spelled, in key order.
    pub fn made_tag_paths(&self) -> Vec<String> {
        self.made_tags.values().filter(|tag| tag.is_live()).map(|tag| tag.path.clone()).collect()
    }

    /// Whether a made tag is `path` or lies under it (any case): the tree shows `path` then.
    pub fn made_tag_shows(&self, path: &str) -> bool {
        self.made_tags.iter().any(|(made, tag)| tag.is_live() && organize::tag_within(made, path))
    }

    /// Makes the tag `path` ([`organize::clean_tag`]), at `now`. Nothing (false) for an empty
    /// path, a path a made tag already shows ([`VaultPrefs::made_tag_shows`]) or a new tag past
    /// [`MADE_TAGS_MAX`]; a deleted one comes back. Drops deletions older than
    /// [`MADE_TAG_REMOVALS_KEPT_MS`] (that alone doesn't count). Returns whether it was made.
    pub fn create_tag(&mut self, path: &str, now: i64) -> bool {
        self.prune_made_tags(now);
        let path = organize::clean_tag(path);
        let key = organize::tag_key(&path);
        if key.is_empty() || self.made_tag_shows(&key) {
            return false;
        }
        if self.made_tags.values().filter(|tag| tag.is_live()).count() >= MADE_TAGS_MAX {
            return false;
        }
        let at = now.max(self.made_tags.get(&key).map_or(0, |had| had.at + 1));
        self.made_tags.insert(key, MadeTag { path, at, removed: false });
        true
    }

    /// Moves the made tags along when the tag `from` is renamed to `to` ([`organize::rename_tag`]):
    /// `from` and the made tags under it go to their new paths ([`organize::moved_path`]; a change
    /// of case only respells them); renamed to nothing ([`organize::delete_tag`]) they are
    /// deleted. A new path made already keeps its own. At `now`; returns whether anything changed.
    pub fn move_made_tags(&mut self, from: &str, to: &str, now: i64) -> bool {
        let pruned = self.prune_made_tags(now);
        let from = organize::clean_tag(from);
        if from.is_empty() {
            return pruned;
        }
        let moves: Vec<(String, Option<String>)> = self
            .made_tags
            .iter()
            .filter(|(key, tag)| tag.is_live() && organize::tag_within(key, &from))
            .filter_map(|(key, tag)| {
                let moved = organize::moved_path(&tag.path, &from, to);
                (moved.as_deref() != Some(tag.path.as_str())).then(|| (key.clone(), moved))
            })
            .collect();
        if moves.is_empty() {
            return pruned;
        }
        let set = |tags: &mut BTreeMap<String, MadeTag>, key: &str, path: Option<String>| {
            let at = now.max(tags.get(key).map_or(0, |had| had.at + 1));
            let removed = path.is_none();
            tags.insert(key.to_owned(), MadeTag { path: path.unwrap_or_default(), at, removed });
        };
        // Every old path that goes first, so one moving onto another's old path (`A` → `A/B`)
        // still lands.
        for (key, moved) in &moves {
            if moved.as_ref().map(|moved| organize::tag_key(moved)).as_ref() != Some(key) {
                set(&mut self.made_tags, key, None);
            }
        }
        for (key, moved) in moves {
            let Some(moved) = moved else { continue };
            let moved_key = organize::tag_key(&moved);
            // Only the spelling changed: respelled where it is.
            if moved_key == key || !self.made_tags.get(&moved_key).is_some_and(MadeTag::is_live) {
                set(&mut self.made_tags, &moved_key, Some(moved));
            }
        }
        true
    }

    /// Drops made-tag deletions older than [`MADE_TAG_REMOVALS_KEPT_MS`] at `now`. Returns whether
    /// any went.
    fn prune_made_tags(&mut self, now: i64) -> bool {
        let horizon = now.saturating_sub(MADE_TAG_REMOVALS_KEPT_MS);
        let before = self.made_tags.len();
        self.made_tags.retain(|_, tag| tag.is_live() || tag.at >= horizon);
        self.made_tags.len() != before
    }
}

impl VaultPrefs {
    /// The custom order of the tag `path` (any case, any spacing): item ids, first shown first,
    /// each once. `None` when it has none. Ids of items no longer in the tag may be among them
    /// ([`UnlockedVault::tag_order`] leaves those out).
    pub fn tag_order(&self, path: &str) -> Option<Vec<ItemId>> {
        self.tag_orders.get(&organize::tag_key(path)).filter(|order| order.is_live()).map(TagOrder::item_ids)
    }

    /// Sets the custom order of the tag `path` to `ids` (each kept once, the first
    /// [`TAG_ORDER_IDS_MAX`]), at `now`; no ids takes the order away. Nothing for an empty path or
    /// a new tag past [`TAG_ORDERS_MAX`]. Drops removals older than [`TAG_ORDER_REMOVALS_KEPT_MS`].
    /// Returns whether anything changed.
    pub fn set_tag_order(&mut self, path: &str, ids: &[ItemId], now: i64) -> bool {
        let pruned = self.prune_tag_orders(now);
        let key = organize::tag_key(path);
        if key.is_empty() {
            return pruned;
        }
        let ids = TagOrder::kept_ids(ids);
        let had = self.tag_orders.get(&key);
        if had.map_or(&[] as &[String], |had| had.ids.as_slice()) == ids.as_slice() {
            return pruned;
        }
        let adding = !had.is_some_and(TagOrder::is_live);
        if adding && self.tag_orders.values().filter(|order| order.is_live()).count() >= TAG_ORDERS_MAX {
            return pruned;
        }
        let at = now.max(had.map_or(0, |had| had.at + 1));
        self.tag_orders.insert(key, TagOrder { ids, at });
        true
    }

    /// Moves the custom orders along when the tag `from` is renamed to `to`
    /// ([`organize::rename_tag`]): `from`'s and those of the tags under it go to their new paths
    /// ([`organize::moved_path`]); renamed to nothing ([`organize::delete_tag`]) they are
    /// removed. A new path that has an order already keeps its own (the items that came with the
    /// rename list after its ordered ones). At `now`; returns whether anything changed.
    pub fn move_tag_orders(&mut self, from: &str, to: &str, now: i64) -> bool {
        let pruned = self.prune_tag_orders(now);
        let from = organize::clean_tag(from);
        if from.is_empty() {
            return pruned;
        }
        let moves: Vec<(String, Vec<String>, Option<String>)> = self
            .tag_orders
            .iter()
            .filter(|(path, order)| order.is_live() && organize::tag_within(path, &from))
            .map(|(path, order)| (path.clone(), order.ids.clone(), organize::moved_path(path, &from, to).map(|moved| organize::tag_key(&moved))))
            // Only the case changed: it stays where it is.
            .filter(|(path, _, moved)| moved.as_ref() != Some(path))
            .collect();
        if moves.is_empty() {
            return pruned;
        }
        let set = |orders: &mut BTreeMap<String, TagOrder>, path: &str, ids: Vec<String>| {
            let at = now.max(orders.get(path).map_or(0, |had| had.at + 1));
            orders.insert(path.to_owned(), TagOrder { ids, at });
        };
        // Every old path first, so one moving onto another's old path (`A` → `A/B`) still lands.
        for (path, _, _) in &moves {
            set(&mut self.tag_orders, path, Vec::new());
        }
        for (_, ids, moved) in moves {
            if let Some(moved) = moved.filter(|moved| !self.tag_orders.get(moved).is_some_and(TagOrder::is_live)) {
                set(&mut self.tag_orders, &moved, ids);
            }
        }
        true
    }

    /// Drops tag order removals older than [`TAG_ORDER_REMOVALS_KEPT_MS`] at `now`. Returns
    /// whether any went.
    fn prune_tag_orders(&mut self, now: i64) -> bool {
        let horizon = now.saturating_sub(TAG_ORDER_REMOVALS_KEPT_MS);
        let before = self.tag_orders.len();
        self.tag_orders.retain(|_, order| order.is_live() || order.at >= horizon);
        self.tag_orders.len() != before
    }

    /// The custom order of the Favorites list: item ids, first shown first, each once. `None`
    /// when it has none. Ids of items no longer favorite may be among them
    /// ([`UnlockedVault::favorites_order`] leaves those out).
    pub fn favorites_order(&self) -> Option<Vec<ItemId>> {
        self.favorites_order.as_ref().filter(|order| order.is_live()).map(TagOrder::item_ids)
    }

    /// Sets the custom order of the Favorites list to `ids` (each kept once, the first
    /// [`TAG_ORDER_IDS_MAX`]), at `now`; no ids takes the order away (kept as a removal for the
    /// merge). Returns whether anything changed.
    pub fn set_favorites_order(&mut self, ids: &[ItemId], now: i64) -> bool {
        let ids = TagOrder::kept_ids(ids);
        let had = self.favorites_order.as_ref();
        if had.map_or(&[] as &[String], |had| had.ids.as_slice()) == ids.as_slice() {
            return false;
        }
        let at = now.max(had.map_or(0, |had| had.at + 1));
        self.favorites_order = Some(TagOrder { ids, at });
        true
    }
}

impl VaultPrefs {
    /// The excluded apps that exclude something, by package, sorted.
    pub fn excluded_app_list(&self) -> Vec<(String, ExcludedApp)> {
        self.excluded_apps.iter().filter(|(_, app)| app.is_live()).map(|(package, app)| (package.clone(), *app)).collect()
    }

    /// The app `package` (any case) when it excludes something.
    pub fn excluded_app(&self, package: &str) -> Option<ExcludedApp> {
        self.excluded_apps.get(&app_key(package)).copied().filter(ExcludedApp::is_live)
    }

    /// Sets what Keycove stays out of in the app `package` (any case), at `now` (later than what
    /// it had, should the clock lag); all three off removes it. Nothing for a package that can't
    /// be one ([`app_key`]) or a new app past [`EXCLUDED_APPS_MAX`]. Drops removals older than
    /// [`EXCLUDED_APP_REMOVALS_KEPT_MS`]. Returns whether anything changed.
    pub fn set_excluded_app(&mut self, package: &str, save: bool, bubble: bool, fill: bool, now: i64) -> bool {
        let pruned = self.prune_excluded_apps(now);
        let key = app_key(package);
        if key.is_empty() {
            return pruned;
        }
        let had = self.excluded_apps.get(&key).copied();
        let live = had.filter(ExcludedApp::is_live);
        let removing = !(save || bubble || fill);
        if removing {
            if live.is_none() {
                return pruned;
            }
        } else if live.is_some_and(|had| (had.save, had.bubble, had.fill) == (save, bubble, fill)) {
            return pruned;
        }
        if live.is_none() && self.excluded_apps.values().filter(|app| app.is_live()).count() >= EXCLUDED_APPS_MAX {
            return pruned;
        }
        let at = now.max(had.map_or(0, |had| had.at + 1));
        self.excluded_apps.insert(key, ExcludedApp { save, bubble, fill, at, removed: removing });
        true
    }

    /// Drops excluded-app removals older than [`EXCLUDED_APP_REMOVALS_KEPT_MS`] at `now`. Returns
    /// whether any went.
    fn prune_excluded_apps(&mut self, now: i64) -> bool {
        let horizon = now.saturating_sub(EXCLUDED_APP_REMOVALS_KEPT_MS);
        let before = self.excluded_apps.len();
        self.excluded_apps.retain(|_, app| app.is_live() || app.at >= horizon);
        self.excluded_apps.len() != before
    }
}

/// A new id for the generator's history: 16 random bytes, as hex.
fn history_id() -> Result<String> {
    let bytes: [u8; 16] = keycove_crypto::random_array()?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn prefs_context(vault: &UnlockedVault) -> Vec<u8> {
    context("vault-prefs", &[vault.header.vault_id.as_bytes()])
}

pub(super) fn load_sealed(conn: &Connection) -> Result<Option<Vec<u8>>> {
    Ok(conn.query_row("SELECT value FROM meta WHERE key = ?1", params![META_KEY], |row| row.get(0)).optional()?)
}

pub(super) fn store_sealed(conn: &Connection, sealed: &[u8]) -> Result<()> {
    conn.execute("INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)", params![META_KEY, sealed])?;
    Ok(())
}

impl UnlockedVault {
    /// Opens sealed settings (this vault's, or another device's from a snapshot).
    pub(super) fn open_prefs(&self, sealed: &[u8]) -> Option<VaultPrefs> {
        let plain = open(&self.vault_key, sealed, &prefs_context(self)).ok()?;
        serde_json::from_slice(plain.expose()).ok()
    }

    pub(super) fn seal_prefs(&self, prefs: &VaultPrefs) -> Result<Vec<u8>> {
        let json = serde_json::to_vec(prefs).map_err(|_| crate::Error::Corrupt(keycove_i18n::t("the preferences couldn’t be saved")))?;
        Ok(seal(&self.vault_key, &json, &prefs_context(self))?)
    }

    /// The vault's settings; empty when there are none yet (or they don't open).
    pub fn prefs(&self) -> VaultPrefs {
        load_sealed(&self.conn).ok().flatten().and_then(|sealed| self.open_prefs(&sealed)).unwrap_or_default()
    }

    /// Changes the settings with `edit`, which returns whether it changed them; they are written
    /// (and go to the other devices with the next snapshot) only then. Returns that.
    pub fn edit_prefs(&mut self, edit: impl FnOnce(&mut VaultPrefs) -> bool) -> Result<bool> {
        let mut prefs = self.prefs();
        if !edit(&mut prefs) {
            return Ok(false);
        }
        let sealed = self.seal_prefs(&prefs)?;
        store_sealed(&self.conn, &sealed)?;
        Ok(true)
    }

    /// The password generator's history: the passwords copied or used from a generator that are
    /// still kept, newest first. Empty when the history is off.
    pub fn generator_history(&self) -> Vec<GeneratedEntry> {
        self.prefs()
            .generated_history(crate::now_ms())
            .into_iter()
            .map(|(id, password, at)| GeneratedEntry { id: id.to_owned(), password: SecretString::new(password), at })
            .collect()
    }

    /// Puts a password copied or used from a generator into the history (synced with the
    /// vault). The same password as the newest one only moves that one to now. Nothing when the
    /// history is off or the password empty. Returns whether the history changed.
    pub fn remember_generated(&mut self, password: &str) -> Result<bool> {
        if password.is_empty() {
            return Ok(false);
        }
        let id = history_id()?;
        let now = crate::now_ms();
        self.edit_prefs(|prefs| prefs.remember_generated(id, password, now))
    }

    /// Removes one password from the history. Returns whether the history changed.
    pub fn forget_generated(&mut self, id: &str) -> Result<bool> {
        let now = crate::now_ms();
        self.edit_prefs(|prefs| prefs.forget_generated(id, now))
    }

    /// Removes every password from the history. Returns whether it changed.
    pub fn clear_generated(&mut self) -> Result<bool> {
        let now = crate::now_ms();
        self.edit_prefs(|prefs| prefs.clear_generated(now))
    }

    /// Hours the history keeps a password, one of [`GENERATOR_HISTORY_CHOICES`]; 0 = off.
    pub fn generator_history_hours(&self) -> u32 {
        self.prefs().history_hours()
    }

    /// Sets how long the history keeps a password (synced; snapped to a choice). 0 turns it off
    /// and removes every password in it. Returns whether anything changed.
    pub fn set_generator_history_hours(&mut self, hours: u32) -> Result<bool> {
        let now = crate::now_ms();
        self.edit_prefs(|prefs| prefs.set_history_hours(hours, now))
    }

    /// The generator's templates, sorted by name; their rules normalized.
    pub fn generator_templates(&self) -> Vec<GeneratorTemplate> {
        self.prefs().generator_templates()
    }

    /// Saves `rules` as a template called `name` (synced): over the template of that name (any
    /// case) when there is one. Fails for an empty name, or a new template past
    /// [`GENERATOR_TEMPLATES_MAX`]. Returns the template's id.
    pub fn save_generator_template(&mut self, name: &str, rules: &PasswordRules) -> Result<String> {
        let id = history_id()?;
        let now = crate::now_ms();
        let mut saved = Err(Error::NotFound);
        self.edit_prefs(|prefs| {
            saved = prefs.save_template(id, name, rules, now);
            saved.as_ref().is_ok_and(|(_, changed)| *changed)
        })?;
        saved.map(|(id, _)| id)
    }

    /// Renames a template. Fails for an empty name or one another template has. Returns whether
    /// it changed.
    pub fn rename_generator_template(&mut self, id: &str, name: &str) -> Result<bool> {
        let now = crate::now_ms();
        let mut renamed = Ok(false);
        self.edit_prefs(|prefs| {
            renamed = prefs.rename_template(id, name, now);
            renamed.as_ref().is_ok_and(|changed| *changed)
        })?;
        renamed
    }

    /// Deletes a template. Returns whether it was there.
    pub fn delete_generator_template(&mut self, id: &str) -> Result<bool> {
        let now = crate::now_ms();
        self.edit_prefs(|prefs| prefs.delete_template(id, now))
    }

    /// The template the generator's `rules` are (see [`same_rules`]), to show it chosen; `None`:
    /// custom settings.
    pub fn generator_template_matching(&self, rules: &PasswordRules) -> Option<String> {
        self.prefs().template_matching(rules)
    }

    /// The icon of the tag `path` (any case), an id of [`organize::TAG_ICONS`] or one a newer
    /// build knows; `None`: the default tag glyph.
    pub fn tag_icon(&self, path: &str) -> Option<String> {
        self.prefs().tag_icon(path).map(str::to_owned)
    }

    /// Every tag icon: tag path as compared ([`organize::tag_key`]: cleaned, lowercase) → icon id.
    /// [`organize::fill_tag_icons`] puts them on a tag tree.
    pub fn tag_icons(&self) -> BTreeMap<String, String> {
        self.prefs().tag_icon_map()
    }

    /// Sets the icon of the tag `path` (synced); `None` (or empty) takes it back to the default.
    /// The icon is that path's own: the tags under it keep theirs. Nothing for an empty path, an
    /// id that can't be one, or a new tag past [`TAG_ICONS_MAX`]. Returns whether it changed.
    pub fn set_tag_icon(&mut self, path: &str, icon: Option<&str>) -> Result<bool> {
        let now = crate::now_ms();
        self.edit_prefs(|prefs| prefs.set_tag_icon(path, icon, now))
    }

    /// The colour of the tag `path`'s icon (any case): an id of [`organize::TAG_COLORS`]
    /// ([`organize::tag_color`] gives its shade for each theme). `None`: the icon's usual colour
    /// (also for an id only a newer build knows).
    pub fn tag_color(&self, path: &str) -> Option<String> {
        self.prefs().tag_color(path).map(str::to_owned)
    }

    /// Every tag colour: tag path as compared ([`organize::tag_key`]: cleaned, lowercase) → colour
    /// id. [`organize::fill_tag_colors`] puts them on a tag tree ([`organize::vault_tag_tree`]
    /// does).
    pub fn tag_colors(&self) -> BTreeMap<String, String> {
        self.prefs().tag_color_map()
    }

    /// Sets the colour of the tag `path`'s icon (synced); `None` (or empty) takes it back to the
    /// icon's usual colour. The colour is that path's own: the tags under it keep theirs; renaming
    /// the tag carries it, deleting it drops it. Ids not in [`organize::TAG_COLORS`] are ignored
    /// (`Ok(false)`, nothing changes), as are an empty path and a new tag past [`TAG_COLORS_MAX`].
    /// Returns whether it changed.
    pub fn set_tag_color(&mut self, path: &str, color: Option<&str>) -> Result<bool> {
        let now = crate::now_ms();
        self.edit_prefs(|prefs| prefs.set_tag_color(path, color, now))
    }

    /// Moves the tag icons, their colours, the made tags and the tag orders along a rename (see
    /// [`VaultPrefs::move_tag_icons`], [`VaultPrefs::move_tag_colors`],
    /// [`VaultPrefs::move_made_tags`], [`VaultPrefs::move_tag_orders`]), in one write.
    pub(crate) fn move_tag_prefs(&mut self, from: &str, to: &str) -> Result<bool> {
        let now = crate::now_ms();
        self.edit_prefs(|prefs| {
            prefs.move_tag_icons(from, to, now) | prefs.move_tag_colors(from, to, now) | prefs.move_made_tags(from, to, now) | prefs.move_tag_orders(from, to, now)
        })
    }

    /// Whether the item `id` is (still) in the tag `tag`'s list as far as a tag order cares: it
    /// carries the tag or one under it, whatever its state (trashed or archived items keep their
    /// place for when they come back), or it is in a locked section (its tags can't be seen).
    fn in_tag_order(&self, id: ItemId, tag: &str) -> bool {
        self.entry(id).is_some_and(|entry| entry.locked || organize::has_tag(&entry.overview.tags, tag))
    }

    /// The custom order the person put the tag `tag`'s items in (synced; any case): item ids,
    /// first shown first, only those still in the tag. `None` when the tag has none (or none of
    /// its items are still in the tag): the lists then open the tag in another sort.
    /// [`crate::listing::custom_order`] puts a list in it; [`crate::listing::list_vault`] does
    /// that for [`crate::listing::Sort::Custom`].
    pub fn tag_order(&self, tag: &str) -> Option<Vec<ItemId>> {
        let order: Vec<ItemId> = self.prefs().tag_order(tag)?.into_iter().filter(|id| self.in_tag_order(*id, tag)).collect();
        (!order.is_empty()).then_some(order)
    }

    /// Keeps `ids` as the custom order of the tag `tag` (synced; any case): what a drag in the
    /// tag's list saves ([`crate::listing::move_in_order`]). Ids not in the tag are left out,
    /// repeats kept once; none left takes the order away (the tag opens in another sort again).
    /// The order is that path's own: the tags under it keep theirs. Renaming the tag carries it
    /// along, deleting it drops it. Nothing for an empty tag or a new one past [`TAG_ORDERS_MAX`].
    /// Returns whether it changed.
    pub fn set_tag_order(&mut self, tag: &str, ids: &[ItemId]) -> Result<bool> {
        let ids: Vec<ItemId> = ids.iter().copied().filter(|id| self.in_tag_order(*id, tag)).collect();
        let now = crate::now_ms();
        self.edit_prefs(|prefs| prefs.set_tag_order(tag, &ids, now))
    }

    /// Whether the item `id` is (still) in the Favorites list as far as its order cares: it is
    /// favorite, whatever its state (trashed or archived favorites keep their place for when they
    /// come back), or it is in a locked section (whether it is favorite can't be seen).
    fn in_favorites_order(&self, id: ItemId) -> bool {
        self.entry(id).is_some_and(|entry| entry.locked || entry.overview.favorite)
    }

    /// The custom order the person put the Favorites list in (synced): item ids, first shown
    /// first, only those still favorite. `None` when it has none (or none of its items are still
    /// favorite): the lists then open Favorites in another sort. [`crate::listing::list_vault`]
    /// applies it for [`crate::listing::Sort::Custom`].
    pub fn favorites_order(&self) -> Option<Vec<ItemId>> {
        let order: Vec<ItemId> = self.prefs().favorites_order()?.into_iter().filter(|id| self.in_favorites_order(*id)).collect();
        (!order.is_empty()).then_some(order)
    }

    /// Keeps `ids` as the custom order of the Favorites list (synced): what a drag in it saves
    /// ([`crate::listing::move_in_order`]). Ids not favorite are left out, repeats kept once; none
    /// left takes the order away (Favorites opens in another sort again). Returns whether it
    /// changed.
    pub fn set_favorites_order(&mut self, ids: &[ItemId]) -> Result<bool> {
        let ids: Vec<ItemId> = ids.iter().copied().filter(|id| self.in_favorites_order(*id)).collect();
        let now = crate::now_ms();
        self.edit_prefs(|prefs| prefs.set_favorites_order(&ids, now))
    }

    /// The custom order of the list `category` when it can have one
    /// ([`crate::listing::Category::orderable`]): [`UnlockedVault::favorites_order`] for
    /// Favorites, [`UnlockedVault::tag_order`] for a tag. `None` for every other list, or when it
    /// has none. What the apps ask to open a list in "Custom order".
    pub fn list_order(&self, category: &crate::listing::Category) -> Option<Vec<ItemId>> {
        match category {
            crate::listing::Category::Favorites => self.favorites_order(),
            crate::listing::Category::Tag(tag) => self.tag_order(tag),
            _ => None,
        }
    }

    /// Keeps `ids` as the custom order of the list `category` ([`UnlockedVault::set_favorites_order`],
    /// [`UnlockedVault::set_tag_order`]): what a drag in the list saves. Nothing (`false`) for a
    /// list that can't have one. Returns whether it changed.
    pub fn set_list_order(&mut self, category: &crate::listing::Category, ids: &[ItemId]) -> Result<bool> {
        match category {
            crate::listing::Category::Favorites => self.set_favorites_order(ids),
            crate::listing::Category::Tag(tag) => self.set_tag_order(tag, ids),
            _ => Ok(false),
        }
    }

    /// The tags made without items ([`UnlockedVault::create_tag`]) not deleted, as spelled.
    /// [`organize::vault_tag_tree`] shows them (with the levels above them) beside the items' tags.
    pub fn made_tags(&self) -> Vec<String> {
        self.prefs().made_tag_paths()
    }

    /// Makes the tag `path` ([`organize::clean_tag`]; `Parent/Name` for one under another) on its
    /// own, with no items (synced): it shows in the tag tree, counting 0 until items carry it, and
    /// stays until it is deleted ([`organize::delete_tag`]), even when the last item carrying it
    /// lets go. The levels above it show by themselves (only `path` is kept). Nothing (false) for
    /// an empty path, a tag the tree already shows (items outside the trash, the archive and a
    /// locked section carry it or one under it, or a made tag is it or lies under it; any case),
    /// or a new tag past [`MADE_TAGS_MAX`]. Returns whether it was made.
    pub fn create_tag(&mut self, path: &str) -> Result<bool> {
        let path = organize::clean_tag(path);
        if path.is_empty() {
            return Ok(false);
        }
        let carried = self
            .entries()
            .iter()
            .any(|entry| !entry.locked && entry.overview.active() && organize::has_tag(&entry.overview.tags, &path));
        if carried {
            return Ok(false);
        }
        let now = crate::now_ms();
        self.edit_prefs(|prefs| prefs.create_tag(&path, now))
    }

    /// The Android apps Keycove stays out of (synced), by package (lowercase), sorted: what each
    /// excludes ([`ExcludedApp`]). Only ones that exclude something.
    pub fn excluded_apps(&self) -> Vec<(String, ExcludedApp)> {
        self.prefs().excluded_app_list()
    }

    /// The app `package` (any case) when Keycove stays out of something there.
    pub fn excluded_app(&self, package: &str) -> Option<ExcludedApp> {
        self.prefs().excluded_app(package)
    }

    /// Sets what Keycove stays out of in the app `package` (synced): no offer to save new logins
    /// (`save`), no floating button (`bubble`), no autofill suggestions (`fill`). All three off
    /// removes it. Nothing for a package that can't be one or a new app past
    /// [`EXCLUDED_APPS_MAX`]. Returns whether anything changed.
    pub fn set_excluded_app(&mut self, package: &str, save: bool, bubble: bool, fill: bool) -> Result<bool> {
        let now = crate::now_ms();
        self.edit_prefs(|prefs| prefs.set_excluded_app(package, save, bubble, fill, now))
    }

    /// Takes the app `package` off the excluded apps. Returns whether anything changed.
    pub fn remove_excluded_app(&mut self, package: &str) -> Result<bool> {
        self.set_excluded_app(package, false, false, false)
    }

    /// Writes the history without what has expired (see [`VaultPrefs::prune_generated`]), so
    /// expired passwords don't stay in the file. Done on unlock and after a merge; listing
    /// leaves expired ones out by itself. Returns whether anything was dropped.
    pub fn prune_generated(&mut self) -> Result<bool> {
        let now = crate::now_ms();
        self.edit_prefs(|prefs| prefs.prune_generated(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(on: bool, at: i64) -> Mark {
        Mark { on, at }
    }

    #[test]
    fn merging_keeps_both_devices_additions_and_removals() {
        // Both start with a.com and b.com. One device adds c.com and removes a.com; the other adds
        // d.com and removes b.com, at about the same time.
        let base: VaultPrefs = VaultPrefs {
            never_save: [("a.com".into(), mark(true, 10)), ("b.com".into(), mark(true, 10))].into(),
            ..VaultPrefs::default()
        };
        let mut one = base.clone();
        one.never_save.insert("c.com".into(), mark(true, 20));
        one.never_save.insert("a.com".into(), mark(false, 21));
        let mut two = base.clone();
        two.never_save.insert("d.com".into(), mark(true, 22));
        two.never_save.insert("b.com".into(), mark(false, 19));

        let mut here = one.clone();
        assert!(here.merge(&two));
        let mut there = two.clone();
        assert!(there.merge(&one));
        assert_eq!(here, there);
        assert_eq!(here.never_save_sites(), ["c.com", "d.com"]);
        // Merging again changes nothing.
        assert!(!here.merge(&two) && !here.merge(&one));
    }

    #[test]
    fn the_later_mark_wins_and_off_wins_a_tie() {
        let mut here = VaultPrefs { never_save: [("a.com".into(), mark(false, 5))].into(), ..VaultPrefs::default() };
        let readded = VaultPrefs { never_save: [("a.com".into(), mark(true, 6))].into(), ..VaultPrefs::default() };
        assert!(here.merge(&readded));
        assert_eq!(here.never_save_sites(), ["a.com"]);
        let tie = VaultPrefs { never_save: [("a.com".into(), mark(false, 6))].into(), ..VaultPrefs::default() };
        assert!(here.merge(&tie));
        assert!(here.never_save_sites().is_empty());
        let mut tie_back = VaultPrefs { never_save: [("a.com".into(), mark(true, 6))].into(), ..VaultPrefs::default() };
        assert!(tie_back.merge(&here));
        assert!(tie_back.never_save_sites().is_empty());
    }

    #[test]
    fn setting_moves_forward_even_with_a_lagging_clock() {
        let mut prefs = VaultPrefs { never_save: [("a.com".into(), mark(true, i64::MAX - 10))].into(), ..VaultPrefs::default() };
        assert!(prefs.set_never_save("a.com", false));
        assert_eq!(prefs.never_save["a.com"], mark(false, i64::MAX - 9));
        assert!(!prefs.set_never_save("a.com", false));
        assert!(!prefs.set_never_save("new.com", false));
        // A newer build's fields come along.
        let newer: VaultPrefs = serde_json::from_str(r#"{"never_save":{},"future":[1]}"#).unwrap();
        let mut older = VaultPrefs::default();
        assert!(older.merge(&newer));
        assert_eq!(serde_json::to_value(&older).unwrap(), serde_json::json!({"future": [1]}));
    }

    const H: i64 = HOUR_MS;

    fn live(password: &str, at: i64) -> Generated {
        Generated { password: Some(password.into()), at, removed_at: None }
    }

    fn gone(at: i64, removed_at: i64) -> Generated {
        Generated { password: None, at, removed_at: Some(removed_at) }
    }

    fn history(prefs: &VaultPrefs, now: i64) -> Vec<String> {
        prefs.generated_history(now).into_iter().map(|(_, password, _)| password.to_owned()).collect()
    }

    fn both_ways(one: &VaultPrefs, two: &VaultPrefs) -> VaultPrefs {
        let mut here = one.clone();
        here.merge(two);
        let mut there = two.clone();
        there.merge(one);
        assert_eq!(here, there);
        // Merging again changes nothing.
        assert!(!here.merge(two) && !here.merge(one));
        here
    }

    #[test]
    fn the_history_merges_the_same_both_ways_and_a_removal_wins() {
        let now = 100 * H;
        let one = VaultPrefs {
            generated: [("a".into(), live("pa", now - 3)), ("b".into(), gone(now - 2, now - 1)), ("c".into(), live("pc", now - 5))].into(),
            ..VaultPrefs::default()
        };
        let two = VaultPrefs {
            // "b" was bumped there after it was removed here: the removal still wins. "c" was
            // copied again later there: the later one wins.
            generated: [("b".into(), live("pb", now)), ("c".into(), live("pc", now - 1)), ("d".into(), live("pd", now - 4))].into(),
            ..VaultPrefs::default()
        };
        let merged = both_ways(&one, &two);
        assert_eq!(history(&merged, now), ["pc", "pa", "pd"]);
        assert!(!merged.generated["b"].is_live());
        // Two removals of the same password settle on the later one, either way round.
        let early = VaultPrefs { generated: [("x".into(), gone(5, 6))].into(), ..VaultPrefs::default() };
        let late = VaultPrefs { generated: [("x".into(), gone(5, 9))].into(), ..VaultPrefs::default() };
        assert_eq!(both_ways(&early, &late).generated["x"], gone(5, 9));
    }

    #[test]
    fn the_time_setting_goes_to_the_last_writer() {
        let at = |value, at| VaultPrefs { history_hours: Some(Setting { value, at }), ..VaultPrefs::default() };
        assert_eq!(both_ways(&at(1, 5), &at(168, 6)).history_hours(), 168);
        assert_eq!(both_ways(&at(720, 9), &at(1, 6)).history_hours(), 720);
        // At the same time the smaller one, on every device.
        assert_eq!(both_ways(&at(720, 7), &at(24, 7)).history_hours(), 24);
        // Unset is the default; a value no choice has reads as the default too.
        assert_eq!(VaultPrefs::default().history_hours(), GENERATOR_HISTORY_HOURS);
        assert_eq!(at(5, 1).history_hours(), GENERATOR_HISTORY_HOURS);
        let mut prefs = VaultPrefs::default();
        assert!(prefs.set_history_hours(7, 10));
        assert_eq!(prefs.history_hours, Some(Setting { value: GENERATOR_HISTORY_HOURS, at: 10 }));
        assert!(!prefs.set_history_hours(24, 11));
        assert!(prefs.set_history_hours(168, 3));
        assert_eq!(prefs.history_hours, Some(Setting { value: 168, at: 11 }));
    }

    #[test]
    fn expired_passwords_and_removals_drop() {
        let now = 1000 * H;
        let mut prefs = VaultPrefs {
            generated: [
                ("fresh".into(), live("new", now - H)),
                ("old".into(), live("old", now - 25 * H)),
                ("kept-removal".into(), gone(now - 30 * H, now - 2 * H)),
                ("old-removal".into(), gone(now - 30 * H, now - 25 * H)),
            ]
            .into(),
            ..VaultPrefs::default()
        };
        // Listing already leaves the expired one out.
        assert_eq!(history(&prefs, now), ["new"]);
        assert!(prefs.prune_generated(now));
        let mut left: Vec<&str> = prefs.generated.keys().map(String::as_str).collect();
        left.sort_unstable();
        assert_eq!(left, ["fresh", "kept-removal"]);
        assert!(!prefs.prune_generated(now));
        // A shorter time drops more.
        assert!(prefs.set_history_hours(1, now));
        assert_eq!(history(&prefs, now), ["new"]);
        assert!(prefs.prune_generated(now + 2 * H));
        assert!(prefs.generated.is_empty());
    }

    #[test]
    fn turning_the_history_off_removes_everything_and_records_nothing() {
        let now = 50 * H;
        let mut prefs = VaultPrefs { generated: [("a".into(), live("pa", now - 1))].into(), ..VaultPrefs::default() };
        assert!(prefs.set_history_hours(0, now));
        assert!(history(&prefs, now).is_empty());
        assert_eq!(prefs.generated["a"], gone(now - 1, now));
        assert!(!prefs.remember_generated("b".into(), "pb", now + 1));
        // The removal outlives what the longest choice keeps, then drops.
        assert!(!prefs.prune_generated(now + 719 * H));
        assert!(prefs.prune_generated(now + 721 * H));
        // A device that still had the password, merged after: it stays removed.
        let mut off = VaultPrefs { history_hours: Some(Setting { value: 0, at: now }), ..VaultPrefs::default() };
        let other = VaultPrefs { generated: [("c".into(), live("pc", now + 5))].into(), ..VaultPrefs::default() };
        off.merge(&other);
        assert!(off.prune_generated(now + 6));
        assert!(history(&off, now + 6).is_empty() && !off.generated["c"].is_live());
    }

    #[test]
    fn the_same_password_again_moves_to_now_and_the_cap_holds() {
        let mut prefs = VaultPrefs::default();
        assert!(prefs.remember_generated("1".into(), "one", 10));
        assert!(prefs.remember_generated("2".into(), "two", 20));
        // The newest again: no new entry, its time moves.
        assert!(prefs.remember_generated("3".into(), "two", 30));
        assert_eq!(prefs.generated.len(), 2);
        assert_eq!(prefs.generated["2"].at, 30);
        // An older one again is a new entry.
        assert!(prefs.remember_generated("4".into(), "one", 40));
        assert_eq!(history(&prefs, 40), ["one", "two", "one"]);
        assert!(!prefs.remember_generated("5".into(), "", 50));

        let mut full = VaultPrefs::default();
        for n in 0..GENERATOR_HISTORY_MAX + 5 {
            full.remember_generated(format!("{n:03}"), &format!("p{n}"), 1000 + n as i64);
        }
        let shown = history(&full, 2000);
        assert_eq!(shown.len(), GENERATOR_HISTORY_MAX);
        assert_eq!((shown[0].as_str(), shown[GENERATOR_HISTORY_MAX - 1].as_str()), ("p104", "p5"));
        assert_eq!(full.generated.values().filter(|entry| entry.is_live()).count(), GENERATOR_HISTORY_MAX);
        assert!(!full.generated["000"].is_live());
    }

    #[test]
    fn forgetting_and_clearing_leave_removals() {
        let mut prefs = VaultPrefs::default();
        prefs.remember_generated("a".into(), "pa", 10);
        prefs.remember_generated("b".into(), "pb", 20);
        assert!(prefs.forget_generated("a", 30));
        assert!(!prefs.forget_generated("a", 31));
        assert!(!prefs.forget_generated("nope", 31));
        assert_eq!(history(&prefs, 40), ["pb"]);
        assert!(prefs.clear_generated(50));
        assert!(!prefs.clear_generated(51));
        assert!(history(&prefs, 60).is_empty());
        assert_eq!(prefs.generated.len(), 2);
        // The password never shows in a debug print.
        assert!(!format!("{:?}", live("secret", 1)).contains("secret"));
    }

    fn rules(length: usize, symbols: &str) -> PasswordRules {
        PasswordRules { length, symbol_mask: generator::symbol_mask(symbols), ..PasswordRules::default() }
    }

    fn names(prefs: &VaultPrefs) -> Vec<String> {
        prefs.generator_templates().into_iter().map(|template| template.name).collect()
    }

    #[test]
    fn templates_save_over_the_same_name_and_refuse_an_empty_one() {
        let mut prefs = VaultPrefs::default();
        let (bank, changed) = prefs.save_template("1".into(), "  Bank ", &rules(16, "-_"), 10).unwrap();
        assert!(changed && bank == "1");
        prefs.save_template("2".into(), "alpha", &rules(30, "!"), 11).unwrap();
        assert_eq!(names(&prefs), ["alpha", "Bank"]);
        // The same name in any case saves over it.
        let (again, changed) = prefs.save_template("3".into(), "BANK", &rules(12, "_-"), 12).unwrap();
        assert!(changed && again == "1");
        assert_eq!(names(&prefs), ["alpha", "BANK"]);
        assert_eq!(prefs.generator_templates()[1].rules, rules(12, "-_"));
        assert!(!prefs.save_template("4".into(), "BANK", &rules(12, "-_"), 13).unwrap().1);
        assert!(prefs.save_template("5".into(), "   ", &rules(12, ""), 14).is_err());
        // Out-of-range rules come back normalized.
        prefs.save_template("6".into(), "tiny", &PasswordRules { length: 1, ..PasswordRules::default() }, 15).unwrap();
        assert_eq!(prefs.generator_templates()[2].rules.length, PasswordRules::MIN_LENGTH);

        // Renaming: not to another's name, not empty.
        assert!(prefs.rename_template("1", "Alpha", 20).is_err());
        assert!(prefs.rename_template("1", "", 20).is_err());
        assert!(prefs.rename_template("1", "Shop", 20).unwrap());
        assert!(!prefs.rename_template("1", "Shop", 21).unwrap());
        assert!(!prefs.rename_template("nope", "X", 21).unwrap());
        assert!(prefs.delete_template("2", 22));
        assert!(!prefs.delete_template("2", 23));
        assert!(!prefs.rename_template("2", "Back", 24).unwrap());
        assert_eq!(names(&prefs), ["Shop", "tiny"]);
        // A deleted name is free again.
        assert_eq!(prefs.save_template("7".into(), "alpha", &rules(8, "!"), 25).unwrap(), ("7".into(), true));
    }

    #[test]
    fn templates_merge_the_same_both_ways_and_a_deletion_wins_a_tie() {
        let template = |name: &str, at, removed| Template { name: name.into(), rules: TemplateRules::from(rules(16, "!")), at, removed };
        let one = VaultPrefs { templates: [("a".into(), template("A", 5, false)), ("b".into(), template("B", 7, true))].into(), ..VaultPrefs::default() };
        let two = VaultPrefs { templates: [("a".into(), template("A2", 6, false)), ("b".into(), template("B2", 7, false)), ("c".into(), template("C", 1, false))].into(), ..VaultPrefs::default() };
        let merged = both_ways(&one, &two);
        assert_eq!(names(&merged), ["A2", "C"]);
        assert!(merged.templates["b"].removed);
        // A later save brings a deleted one back.
        let revived = VaultPrefs { templates: [("b".into(), template("B3", 8, false))].into(), ..VaultPrefs::default() };
        assert_eq!(names(&both_ways(&merged, &revived)), ["A2", "B3", "C"]);
    }

    #[test]
    fn templates_stop_at_the_cap_and_match_whatever_the_symbol_order() {
        let mut prefs = VaultPrefs::default();
        for n in 0..GENERATOR_TEMPLATES_MAX {
            prefs.save_template(format!("{n}"), &format!("t{n}"), &rules(8 + n, "!"), n as i64).unwrap();
        }
        assert!(prefs.save_template("x".into(), "one more", &rules(8, "!"), 100).is_err());
        // Saving over one still works.
        assert!(prefs.save_template("x".into(), "t0", &rules(9, "!"), 101).unwrap().1);
        assert!(prefs.delete_template("1", 102));
        assert!(prefs.save_template("y".into(), "one more", &rules(10, "@#"), 103).is_ok());

        assert_eq!(prefs.template_matching(&rules(10, "#@")).as_deref(), Some("y"));
        assert_eq!(prefs.template_matching(&rules(10, "#")), None);
        // With symbols off the symbol set doesn't matter.
        let off = |symbols| PasswordRules { symbols: false, ..rules(12, symbols) };
        assert!(prefs.delete_template("2", 104));
        prefs.save_template("z".into(), "no symbols", &off("!"), 105).unwrap();
        assert_eq!(prefs.template_matching(&off("@")).as_deref(), Some("z"));
        assert!(same_rules(&rules(4, "!"), &PasswordRules { length: 2, ..rules(4, "!") }));
    }

    fn icon(icon: &str, at: i64) -> TagIcon {
        TagIcon { icon: icon.into(), at }
    }

    #[test]
    fn tag_icons_set_by_path_in_any_case() {
        let mut prefs = VaultPrefs::default();
        assert!(prefs.set_tag_icon(" Work / Servers ", Some("server"), 10));
        assert_eq!(prefs.tag_icon("work/SERVERS"), Some("server"));
        assert_eq!(prefs.tag_icon("Work"), None, "a tag's icon is its own");
        assert!(!prefs.set_tag_icon("WORK/servers", Some("server"), 11));
        assert!(prefs.set_tag_icon("work/servers", Some("database"), 11));
        assert_eq!(prefs.tag_icons["work/servers"], icon("database", 11));
        // Nothing for an empty path or an id that can't be one.
        assert!(!prefs.set_tag_icon(" / ", Some("star"), 12));
        assert!(!prefs.set_tag_icon("Home", Some("Not An Id"), 12));
        assert!(!prefs.set_tag_icon("Home", None, 12));
        // An id this build doesn't know is kept.
        assert!(prefs.set_tag_icon("Home", Some("rocket_v2"), 12));
        assert_eq!(prefs.tag_icon("home"), Some("rocket_v2"));
        // Back to the default: a removal kept for the merge.
        assert!(prefs.set_tag_icon("home", Some(""), 13));
        assert_eq!(prefs.tag_icon("home"), None);
        assert_eq!(prefs.tag_icons["home"], icon("", 13));
        assert!(!prefs.set_tag_icon("home", None, 14));
        assert_eq!(prefs.tag_icon_map(), BTreeMap::from([("work/servers".to_owned(), "database".to_owned())]));
        // An edit 90 days on drops the removal.
        assert!(prefs.set_tag_icon("x", Some("star"), 13 + TAG_ICON_REMOVALS_KEPT_MS + 1));
        assert!(!prefs.tag_icons.contains_key("home"));
    }

    #[test]
    fn tag_icons_stop_at_the_cap() {
        let mut prefs = VaultPrefs::default();
        for n in 0..TAG_ICONS_MAX {
            assert!(prefs.set_tag_icon(&format!("t{n}"), Some("star"), 1));
        }
        assert!(!prefs.set_tag_icon("one more", Some("star"), 2));
        // Changing one still works, and a removal makes room.
        assert!(prefs.set_tag_icon("t0", Some("key"), 2));
        assert!(prefs.set_tag_icon("t1", None, 3));
        assert!(prefs.set_tag_icon("one more", Some("star"), 4));
    }

    #[test]
    fn tag_icons_merge_the_same_both_ways() {
        let one = VaultPrefs {
            tag_icons: [("a".into(), icon("star", 5)), ("b".into(), icon("", 7)), ("c".into(), icon("key", 3)), ("t".into(), icon("lock", 9))].into(),
            ..VaultPrefs::default()
        };
        let two = VaultPrefs {
            tag_icons: [("a".into(), icon("heart", 6)), ("b".into(), icon("work", 6)), ("d".into(), icon("car", 1)), ("t".into(), icon("key", 9))].into(),
            ..VaultPrefs::default()
        };
        let merged = both_ways(&one, &two);
        assert_eq!(merged.tag_icon("a"), Some("heart"), "the later one");
        assert_eq!(merged.tag_icon("b"), None, "a later removal");
        assert_eq!((merged.tag_icon("c"), merged.tag_icon("d")), (Some("key"), Some("car")));
        assert_eq!(merged.tag_icon("t"), Some("lock"), "at the same time, the larger id");
        // A removal at the same time as an icon loses to it.
        let removed = VaultPrefs { tag_icons: [("a".into(), icon("", 6))].into(), ..VaultPrefs::default() };
        assert_eq!(both_ways(&merged, &removed).tag_icon("a"), Some("heart"));
    }

    #[test]
    fn tag_icons_move_with_a_rename_and_go_with_a_delete() {
        let mut prefs = VaultPrefs::default();
        for (path, id) in [("Work", "work"), ("Work/Servers", "server"), ("Work/Servers/Db", "database"), ("Workshop", "gift"), ("Job/Servers", "cloud")] {
            prefs.set_tag_icon(path, Some(id), 10);
        }
        assert!(prefs.move_tag_icons("work", "Job", 20));
        let map = prefs.tag_icon_map();
        assert_eq!(
            map.iter().map(|(path, icon)| (path.as_str(), icon.as_str())).collect::<Vec<_>>(),
            // Job/Servers had its own: it keeps it.
            [("job", "work"), ("job/servers", "cloud"), ("job/servers/db", "database"), ("workshop", "gift")]
        );
        assert_eq!(prefs.tag_icons["work"], icon("", 20));
        // Only the case: nothing moves.
        assert!(!prefs.move_tag_icons("job", "JOB", 21));
        // Under one of the tags that move: each lands where it goes.
        assert!(prefs.move_tag_icons("Job", "Job/Servers", 22));
        assert_eq!(
            prefs.tag_icon_map().into_iter().collect::<Vec<_>>(),
            [("job/servers", "work"), ("job/servers/servers", "cloud"), ("job/servers/servers/db", "database"), ("workshop", "gift")]
                .map(|(path, icon)| (path.to_owned(), icon.to_owned()))
        );
        // Renamed to nothing: gone, the tags beside it kept.
        assert!(prefs.move_tag_icons("Job", "", 23));
        assert_eq!(prefs.tag_icon_map().into_keys().collect::<Vec<_>>(), ["workshop"]);
        assert!(!prefs.move_tag_icons("nothing", "x", 24));
    }

    #[test]
    fn settings_without_tag_icons_load_and_unknown_ids_round_trip() {
        let old: VaultPrefs = serde_json::from_str(r#"{"never_save":{"a.com":{"on":true,"at":1}}}"#).unwrap();
        assert!(old.tag_icons.is_empty() && old.tag_icon("a").is_none());
        assert!(!serde_json::to_string(&old).unwrap().contains("tag_icons"));
        let newer: VaultPrefs = serde_json::from_str(r#"{"tag_icons":{"work":{"icon":"rocket_v9","at":4},"old":{"icon":"","at":2}}}"#).unwrap();
        assert_eq!(newer.tag_icon("Work"), Some("rocket_v9"));
        let back: VaultPrefs = serde_json::from_str(&serde_json::to_string(&newer).unwrap()).unwrap();
        assert_eq!(back, newer);
    }

    fn color(color: &str, at: i64) -> TagColorChoice {
        TagColorChoice { color: color.into(), at }
    }

    #[test]
    fn tag_colors_set_by_path_in_any_case_and_only_from_the_palette() {
        let mut prefs = VaultPrefs::default();
        assert!(prefs.set_tag_color(" Work / Servers ", Some("blue"), 10));
        assert_eq!(prefs.tag_color("work/SERVERS"), Some("blue"));
        assert_eq!(prefs.tag_color("Work"), None, "a tag's colour is its own");
        assert!(!prefs.set_tag_color("WORK/servers", Some(" blue "), 11));
        assert!(prefs.set_tag_color("work/servers", Some("red"), 11));
        assert_eq!(prefs.tag_colors["work/servers"], color("red", 11));
        // Nothing for an empty path or an id not in the palette (even one that could be an id).
        assert!(!prefs.set_tag_color(" / ", Some("red"), 12));
        assert!(!prefs.set_tag_color("Home", Some("Red"), 12));
        assert!(!prefs.set_tag_color("Home", Some("magenta"), 12));
        assert!(!prefs.set_tag_color("Home", None, 12));
        assert!(prefs.tag_icons.is_empty(), "the icons are apart");
        // Back to the usual colour: a removal kept for the merge.
        assert!(prefs.set_tag_color("home", Some("green"), 12));
        assert!(prefs.set_tag_color("home", Some(""), 13));
        assert_eq!(prefs.tag_color("home"), None);
        assert_eq!(prefs.tag_colors["home"], color("", 13));
        assert!(!prefs.set_tag_color("home", None, 14));
        assert_eq!(prefs.tag_color_map(), BTreeMap::from([("work/servers".to_owned(), "red".to_owned())]));
        // A lagging clock still moves it forward.
        assert!(prefs.set_tag_color("work/servers", Some("pink"), 5));
        assert_eq!(prefs.tag_colors["work/servers"], color("pink", 12));
        // An edit 90 days on drops the removal.
        assert!(prefs.set_tag_color("x", Some("gray"), 13 + TAG_COLOR_REMOVALS_KEPT_MS + 1));
        assert!(!prefs.tag_colors.contains_key("home"));
        // The cap: changing one still works, a removal makes room.
        let mut full = VaultPrefs::default();
        for n in 0..TAG_COLORS_MAX {
            assert!(full.set_tag_color(&format!("t{n}"), Some("blue"), 1));
        }
        assert!(!full.set_tag_color("one more", Some("blue"), 2));
        assert!(full.set_tag_color("t0", Some("red"), 2));
        assert!(full.set_tag_color("t1", None, 3));
        assert!(full.set_tag_color("one more", Some("blue"), 4));
    }

    #[test]
    fn tag_colors_merge_tag_by_tag_the_same_both_ways() {
        let one = VaultPrefs {
            tag_colors: [("a".into(), color("red", 5)), ("b".into(), color("", 7)), ("c".into(), color("blue", 3)), ("t".into(), color("pink", 9))].into(),
            ..VaultPrefs::default()
        };
        let two = VaultPrefs {
            tag_colors: [("a".into(), color("green", 6)), ("b".into(), color("amber", 6)), ("d".into(), color("cyan", 1)), ("t".into(), color("gray", 9))].into(),
            tag_icons: [("a".into(), icon("star", 1))].into(),
            ..VaultPrefs::default()
        };
        let merged = both_ways(&one, &two);
        assert_eq!(merged.tag_color("a"), Some("green"), "the later one");
        assert_eq!(merged.tag_color("b"), None, "a later removal");
        assert_eq!(merged.tag_colors["b"], color("", 7), "kept as a removal");
        assert_eq!((merged.tag_color("c"), merged.tag_color("d")), (Some("blue"), Some("cyan")));
        assert_eq!(merged.tag_color("t"), Some("pink"), "at the same time, the larger id");
        assert_eq!(merged.tag_icon("a"), Some("star"), "the icon merges on its own");
        // A removal at the same time as a colour loses to it; a later one wins.
        let tie = VaultPrefs { tag_colors: [("a".into(), color("", 6))].into(), ..VaultPrefs::default() };
        assert_eq!(both_ways(&merged, &tie).tag_color("a"), Some("green"));
        let later = VaultPrefs { tag_colors: [("a".into(), color("", 8))].into(), ..VaultPrefs::default() };
        assert_eq!(both_ways(&merged, &later).tag_color("a"), None);
        // A colour only a newer build knows is kept and merged, but reads as none here.
        let newer = VaultPrefs { tag_colors: [("a".into(), color("chartreuse", 20))].into(), ..VaultPrefs::default() };
        let merged = both_ways(&merged, &newer);
        assert_eq!((merged.tag_color("a"), merged.tag_colors["a"].color.as_str()), (None, "chartreuse"));
        assert!(!merged.tag_color_map().contains_key("a"));
    }

    #[test]
    fn tag_colors_move_with_a_rename_and_go_with_a_delete() {
        let mut prefs = VaultPrefs::default();
        for (path, id) in [("Work", "blue"), ("Work/Servers", "green"), ("Work/Servers/Db", "red"), ("Workshop", "amber"), ("Job/Servers", "pink")] {
            assert!(prefs.set_tag_color(path, Some(id), 10));
        }
        prefs.set_tag_icon("Work", Some("work"), 10);
        assert!(prefs.move_tag_colors("work", "Job", 20));
        assert_eq!(
            prefs.tag_color_map().iter().map(|(path, color)| (path.as_str(), color.as_str())).collect::<Vec<_>>(),
            // Job/Servers had its own: it keeps it.
            [("job", "blue"), ("job/servers", "pink"), ("job/servers/db", "red"), ("workshop", "amber")]
        );
        assert_eq!(prefs.tag_colors["work"], color("", 20));
        assert_eq!(prefs.tag_icon("work"), Some("work"), "the icons move with move_tag_icons");
        // Only the case: nothing moves.
        assert!(!prefs.move_tag_colors("job", "JOB", 21));
        // Under one of the tags that move: each lands where it goes.
        assert!(prefs.move_tag_colors("Job", "Job/Servers", 22));
        assert_eq!(
            prefs.tag_color_map().into_iter().collect::<Vec<_>>(),
            [("job/servers", "blue"), ("job/servers/servers", "pink"), ("job/servers/servers/db", "red"), ("workshop", "amber")]
                .map(|(path, color)| (path.to_owned(), color.to_owned()))
        );
        // Renamed to nothing: gone (removals kept for the merge), the tags beside it kept.
        assert!(prefs.move_tag_colors("Job", "", 23));
        assert_eq!(prefs.tag_color_map().into_keys().collect::<Vec<_>>(), ["workshop"]);
        assert_eq!(prefs.tag_colors["job/servers"], color("", 24), "later than its last change");
        assert!(!prefs.move_tag_colors("nothing", "x", 24));
    }

    /// What a build from before tag colours does with them: its settings had no such field, so
    /// `tag_colors` lands in [`VaultPrefs::other`] (flattened), merged by taking it in only when
    /// missing, and written back as it was. Its own fields round-trip as before.
    #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
    struct OlderPrefs {
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        tag_icons: BTreeMap<String, TagIcon>,
        #[serde(flatten)]
        other: serde_json::Map<String, serde_json::Value>,
    }

    impl OlderPrefs {
        /// [`VaultPrefs::merge`] as the older build has it (the parts that matter here).
        fn merge(&mut self, theirs: &OlderPrefs) {
            for (path, icon) in &theirs.tag_icons {
                match self.tag_icons.get(path) {
                    Some(have) if !icon.beats(have) => {}
                    _ => {
                        self.tag_icons.insert(path.clone(), icon.clone());
                    }
                }
            }
            for (key, value) in &theirs.other {
                if !self.other.contains_key(key) {
                    self.other.insert(key.clone(), value.clone());
                }
            }
        }
    }

    fn through<T: Serialize, U: serde::de::DeserializeOwned>(prefs: &T) -> U {
        serde_json::from_str(&serde_json::to_string(prefs).unwrap()).unwrap()
    }

    #[test]
    fn older_builds_carry_tag_colors_without_losing_them() {
        let old: VaultPrefs = serde_json::from_str(r#"{"tag_icons":{"work":{"icon":"work","at":4}}}"#).unwrap();
        assert!(old.tag_colors.is_empty() && !serde_json::to_string(&old).unwrap().contains("tag_colors"));

        let mut newer = VaultPrefs::default();
        newer.set_tag_color("Work", Some("blue"), 10);
        newer.set_tag_color("Home", Some("green"), 10);
        newer.set_tag_color("Home", None, 11);
        let json = serde_json::to_string(&newer).unwrap();
        assert!(json.contains(r#""tag_colors":{"home":{"color":"","at":11},"work":{"color":"blue","at":10}}"#), "{json}");
        assert_eq!(serde_json::from_str::<VaultPrefs>(&json).unwrap(), newer);

        // An older device takes the settings in, changes an icon and sends them back: the colours
        // come back whole, and the icon change lands.
        let mut older = OlderPrefs::default();
        older.merge(&through(&newer));
        older.tag_icons.insert("work".into(), icon("star", 12));
        let back: VaultPrefs = through(&older);
        assert_eq!(back.tag_colors, newer.tag_colors);
        let mut here = newer.clone();
        assert!(here.merge(&back));
        assert_eq!((here.tag_color("work"), here.tag_icon("work")), (Some("blue"), Some("star")));

        // A later change here doesn't reach the older device's copy (it keeps the one it has), so
        // what it sends back is behind: merging that keeps the later colour, entry by entry.
        assert!(here.set_tag_color("work", Some("red"), 20));
        assert!(here.set_tag_color("new", Some("pink"), 20));
        older.merge(&through(&here));
        let behind: VaultPrefs = through(&older);
        assert_eq!(behind.tag_color("work"), Some("blue"));
        let before = here.clone();
        here.merge(&behind);
        assert_eq!(here, before, "nothing older wins");
        assert_eq!((here.tag_color("work"), here.tag_color("new")), (Some("red"), Some("pink")));
        // Nor does a third, newer device that only hears from the older one go wrong: it gets the
        // older copy, then the later one when it next meets this one.
        let mut third: VaultPrefs = behind.clone();
        assert!(third.merge(&here));
        assert_eq!(third.tag_colors, here.tag_colors);
    }

    fn made(path: &str, at: i64, removed: bool) -> MadeTag {
        MadeTag { path: path.into(), at, removed }
    }

    #[test]
    fn made_tags_are_made_once_in_any_case() {
        let mut prefs = VaultPrefs::default();
        assert!(prefs.create_tag(" Work / Servers ", 10));
        assert_eq!(prefs.made_tags["work/servers"], made("Work/Servers", 10, false));
        // The same, or a level above it (the tree shows it already): nothing.
        assert!(!prefs.create_tag("WORK/servers", 11));
        assert!(!prefs.create_tag("work", 11));
        assert!(!prefs.create_tag(" / ", 11));
        // One under it is a tag of its own.
        assert!(prefs.create_tag("Work/Servers/Db", 11));
        assert_eq!(prefs.made_tag_paths(), ["Work/Servers", "Work/Servers/Db"]);
        assert!(prefs.made_tag_shows("WORK") && !prefs.made_tag_shows("Workshop"));
    }

    #[test]
    fn made_tags_stop_at_the_cap() {
        let mut prefs = VaultPrefs::default();
        for n in 0..MADE_TAGS_MAX {
            assert!(prefs.create_tag(&format!("t{n}"), 1));
        }
        assert!(!prefs.create_tag("one more", 2));
        // A deletion makes room.
        assert!(prefs.move_made_tags("t0", "", 3));
        assert!(prefs.create_tag("one more", 4));
    }

    #[test]
    fn made_tags_move_with_a_rename_and_go_with_a_delete() {
        let mut prefs = VaultPrefs::default();
        for path in ["Work", "Work/Servers/Db", "Workshop", "Job/Servers"] {
            assert!(prefs.create_tag(path, 10));
        }
        assert!(prefs.move_made_tags("work", "Job", 20));
        // Job/Servers was made already: it keeps its own; Work/Servers was never made (only implied).
        assert_eq!(prefs.made_tag_paths(), ["Job", "Job/Servers", "Job/Servers/Db", "Workshop"]);
        assert_eq!(prefs.made_tags["work"], made("", 20, true));
        // Only the case: respelled where it is.
        assert!(prefs.move_made_tags("job", "JOB", 21));
        assert_eq!(prefs.made_tags["job"], made("JOB", 21, false));
        assert!(!prefs.move_made_tags("JOB", "JOB", 22));
        // Under one of the tags that move: each lands where it goes.
        assert!(prefs.move_made_tags("Job", "Job/Servers", 22));
        assert_eq!(prefs.made_tag_paths(), ["Job/Servers", "Job/Servers/Servers", "Job/Servers/Servers/Db", "Workshop"]);
        // Renamed to nothing: gone, the tags beside it kept; made again, it comes back later.
        assert!(prefs.move_made_tags("Job", "", 23));
        assert_eq!(prefs.made_tag_paths(), ["Workshop"]);
        assert!(!prefs.move_made_tags("nothing", "x", 24));
        assert!(prefs.create_tag("job", 5));
        assert_eq!(prefs.made_tags["job"], made("job", 23, false), "later than its deletion");
        // An edit 90 days on drops the deletions.
        assert!(prefs.create_tag("x", 100 + MADE_TAG_REMOVALS_KEPT_MS));
        assert!(prefs.made_tags.values().all(MadeTag::is_live));
    }

    #[test]
    fn made_tags_merge_the_same_both_ways() {
        let one = VaultPrefs {
            made_tags: [("a".into(), made("A", 5, false)), ("b".into(), made("", 7, true)), ("c".into(), made("C", 3, false)), ("t".into(), made("t", 9, false))].into(),
            ..VaultPrefs::default()
        };
        let two = VaultPrefs {
            made_tags: [("a".into(), made("", 6, true)), ("b".into(), made("B", 6, false)), ("d".into(), made("D", 1, false)), ("t".into(), made("T", 9, false))].into(),
            ..VaultPrefs::default()
        };
        let merged = both_ways(&one, &two);
        assert_eq!(merged.made_tag_paths(), ["C", "D", "t"], "later deletions win; at the same time the larger spelling");
        // A deletion at the same time as the tag loses to it; a later making brings it back.
        let tie = VaultPrefs { made_tags: [("c".into(), made("", 3, true)), ("a".into(), made("a", 8, false))].into(), ..VaultPrefs::default() };
        assert_eq!(both_ways(&merged, &tie).made_tag_paths(), ["a", "C", "D", "t"]);
    }

    #[test]
    fn settings_without_made_tags_load_and_round_trip() {
        let old: VaultPrefs = serde_json::from_str(r#"{"tag_icons":{"work":{"icon":"work","at":1}}}"#).unwrap();
        assert!(old.made_tags.is_empty() && old.made_tag_paths().is_empty());
        assert!(!serde_json::to_string(&old).unwrap().contains("made_tags"));
        let newer: VaultPrefs = serde_json::from_str(r#"{"made_tags":{"work":{"path":"Work","at":4},"old":{"path":"","at":2,"removed":true}}}"#).unwrap();
        assert_eq!(newer.made_tag_paths(), ["Work"]);
        let json = serde_json::to_string(&newer).unwrap();
        assert!(json.contains(r#""work":{"path":"Work","at":4}"#), "{json}");
        assert_eq!(serde_json::from_str::<VaultPrefs>(&json).unwrap(), newer);
    }

    fn excluded(save: bool, bubble: bool, fill: bool, at: i64, removed: bool) -> ExcludedApp {
        ExcludedApp { save, bubble, fill, at, removed }
    }

    fn excluded_names(prefs: &VaultPrefs) -> Vec<String> {
        prefs.excluded_app_list().into_iter().map(|(package, _)| package).collect()
    }

    #[test]
    fn excluded_apps_set_by_package_in_any_case_and_all_off_removes() {
        let mut prefs = VaultPrefs::default();
        assert!(prefs.set_excluded_app(" Com.Example.Bank ", true, true, true, 10));
        assert_eq!(prefs.excluded_apps["com.example.bank"], excluded(true, true, true, 10, false));
        assert!(!prefs.set_excluded_app("com.example.bank", true, true, true, 11), "the same: nothing");
        assert!(prefs.set_excluded_app("com.example.bank", false, true, false, 11));
        assert_eq!(prefs.excluded_app("COM.EXAMPLE.BANK"), Some(excluded(false, true, false, 11, false)));
        // Not a package: nothing.
        assert!(!prefs.set_excluded_app("  ", true, false, false, 12));
        assert!(!prefs.set_excluded_app("com/example", true, false, false, 12));
        // All three off: removed, kept for the merge; removing again does nothing.
        assert!(prefs.set_excluded_app("com.example.bank", false, false, false, 12));
        assert_eq!(prefs.excluded_apps["com.example.bank"], excluded(false, false, false, 12, true));
        assert!(prefs.excluded_app("com.example.bank").is_none() && excluded_names(&prefs).is_empty());
        assert!(!prefs.set_excluded_app("com.example.bank", false, false, false, 13));
        assert!(!prefs.set_excluded_app("com.never.added", false, false, false, 13));
        // Added again later than its removal, even with a lagging clock.
        assert!(prefs.set_excluded_app("com.example.bank", true, false, false, 5));
        assert_eq!(prefs.excluded_apps["com.example.bank"], excluded(true, false, false, 13, false));
        // An entry with nothing excluded (from a peer) counts as removed.
        let odd: VaultPrefs = serde_json::from_str(r#"{"excluded_apps":{"com.odd":{"at":3}}}"#).unwrap();
        assert!(odd.excluded_app("com.odd").is_none());
    }

    #[test]
    fn excluded_apps_stop_at_the_cap_and_removals_expire() {
        let mut prefs = VaultPrefs::default();
        for n in 0..EXCLUDED_APPS_MAX {
            assert!(prefs.set_excluded_app(&format!("com.app{n}"), true, true, true, 1));
        }
        assert!(!prefs.set_excluded_app("com.one.more", true, true, true, 2));
        // A change to one already there still goes.
        assert!(prefs.set_excluded_app("com.app0", true, false, false, 2));
        // A removal makes room.
        assert!(prefs.set_excluded_app("com.app1", false, false, false, 3));
        assert!(prefs.set_excluded_app("com.one.more", true, true, true, 4));
        assert_eq!(prefs.excluded_apps.len(), EXCLUDED_APPS_MAX + 1);
        // An edit 90 days on drops the removal (that alone counts as a change).
        assert!(prefs.set_excluded_app("com.app2", false, false, false, 3 + EXCLUDED_APP_REMOVALS_KEPT_MS + 1));
        assert!(!prefs.excluded_apps.contains_key("com.app1"));
        assert!(prefs.set_excluded_app("nothing here", true, true, true, 10 + 2 * EXCLUDED_APP_REMOVALS_KEPT_MS), "pruned");
        assert!(!prefs.excluded_apps.contains_key("com.app2"));
    }

    #[test]
    fn excluded_apps_merge_the_same_both_ways() {
        let one = VaultPrefs {
            excluded_apps: [
                ("a".into(), excluded(true, true, true, 5, false)),
                ("b".into(), excluded(false, false, false, 7, true)),
                ("c".into(), excluded(true, false, false, 3, false)),
                ("t".into(), excluded(true, true, false, 9, false)),
            ]
            .into(),
            ..VaultPrefs::default()
        };
        let two = VaultPrefs {
            excluded_apps: [
                ("a".into(), excluded(false, false, false, 6, true)),
                ("b".into(), excluded(true, true, true, 6, false)),
                ("d".into(), excluded(false, true, false, 1, false)),
                ("t".into(), excluded(true, false, false, 9, false)),
            ]
            .into(),
            ..VaultPrefs::default()
        };
        let merged = both_ways(&one, &two);
        assert_eq!(excluded_names(&merged), ["c", "d", "t"], "later removals win");
        assert_eq!(merged.excluded_apps["t"], excluded(true, false, false, 9, false), "at the same time the one excluding less");
        // A removal at the same time as the app wins; a later change brings it back.
        let tie = VaultPrefs {
            excluded_apps: [("c".into(), excluded(false, false, false, 3, true)), ("a".into(), excluded(false, false, true, 8, false))].into(),
            ..VaultPrefs::default()
        };
        assert_eq!(excluded_names(&both_ways(&merged, &tie)), ["a", "d", "t"]);
    }

    #[test]
    fn settings_without_excluded_apps_load_and_round_trip() {
        let old: VaultPrefs = serde_json::from_str(r#"{"made_tags":{"work":{"path":"Work","at":4}}}"#).unwrap();
        assert!(old.excluded_apps.is_empty());
        assert!(!serde_json::to_string(&old).unwrap().contains("excluded_apps"));
        let newer: VaultPrefs = serde_json::from_str(r#"{"excluded_apps":{"com.bank":{"save":true,"bubble":false,"fill":true,"at":4},"com.old":{"at":2,"removed":true}}}"#).unwrap();
        assert_eq!(newer.excluded_app_list(), [("com.bank".to_owned(), excluded(true, false, true, 4, false))]);
        let json = serde_json::to_string(&newer).unwrap();
        assert!(json.contains(r#""com.bank":{"save":true,"bubble":false,"fill":true,"at":4}"#), "{json}");
        assert_eq!(serde_json::from_str::<VaultPrefs>(&json).unwrap(), newer);
    }

    fn ids(count: u8) -> Vec<ItemId> {
        (1..=count).map(|n| ItemId::from_bytes([n; 16])).collect()
    }

    fn order(ids: &[ItemId], at: i64) -> TagOrder {
        TagOrder { ids: ids.iter().map(ItemId::to_string).collect(), at }
    }

    #[test]
    fn tag_orders_set_by_path_in_any_case() {
        let [a, b, c] = ids(3)[..] else { unreachable!() };
        let mut prefs = VaultPrefs::default();
        assert!(prefs.set_tag_order(" Work / Servers ", &[b, a, b, c], 10));
        assert_eq!(prefs.tag_order("work/SERVERS"), Some(vec![b, a, c]), "repeats kept once");
        assert_eq!(prefs.tag_order("Work"), None, "a tag's order is its own");
        assert!(!prefs.set_tag_order("WORK/servers", &[b, a, c], 11), "the same: nothing");
        assert!(prefs.set_tag_order("work/servers", &[c, b, a], 11));
        assert_eq!(prefs.tag_orders["work/servers"], order(&[c, b, a], 11));
        // Nothing for an empty path, nor for no order where there is none.
        assert!(!prefs.set_tag_order(" / ", &[a], 12));
        assert!(!prefs.set_tag_order("Home", &[], 12));
        // No ids: a removal kept for the merge.
        assert!(prefs.set_tag_order("work/servers", &[], 13));
        assert_eq!(prefs.tag_order("work/servers"), None);
        assert_eq!(prefs.tag_orders["work/servers"], order(&[], 13));
        // Set again later than its removal, even with a lagging clock.
        assert!(prefs.set_tag_order("work/servers", &[a], 5));
        assert_eq!(prefs.tag_orders["work/servers"], order(&[a], 14));
        // Ids that can't be item ids (a newer build's?) are skipped when read.
        prefs.tag_orders.insert("x".into(), TagOrder { ids: vec!["nope".into(), a.to_string(), a.to_string()], at: 1 });
        assert_eq!(prefs.tag_order("X"), Some(vec![a]));
        // At most TAG_ORDER_IDS_MAX ids.
        let many: Vec<ItemId> = (0..TAG_ORDER_IDS_MAX as u32 + 5).map(|n| { let mut bytes = [0; 16]; bytes[..4].copy_from_slice(&n.to_be_bytes()); ItemId::from_bytes(bytes) }).collect();
        assert!(prefs.set_tag_order("many", &many, 20));
        assert_eq!(prefs.tag_order("many").map(|order| order.len()), Some(TAG_ORDER_IDS_MAX));
        // An edit 90 days on drops the removal.
        assert!(prefs.set_tag_order("work/servers", &[], 30));
        assert!(prefs.set_tag_order("y", &[a], 30 + TAG_ORDER_REMOVALS_KEPT_MS + 1));
        assert!(!prefs.tag_orders.contains_key("work/servers"));
    }

    #[test]
    fn tag_orders_stop_at_the_cap() {
        let a = ids(1)[0];
        let mut prefs = VaultPrefs::default();
        for n in 0..TAG_ORDERS_MAX {
            assert!(prefs.set_tag_order(&format!("t{n}"), &[a], 1));
        }
        assert!(!prefs.set_tag_order("one more", &[a], 2));
        // Changing one still works, and a removal makes room.
        assert!(prefs.set_tag_order("t0", &ids(2), 2));
        assert!(prefs.set_tag_order("t1", &[], 3));
        assert!(prefs.set_tag_order("one more", &[a], 4));
    }

    #[test]
    fn tag_orders_merge_tag_by_tag_the_same_both_ways() {
        let [a, b, c] = ids(3)[..] else { unreachable!() };
        // Two devices reorder the same tags at about the same time.
        let one = VaultPrefs {
            tag_orders: [("work".into(), order(&[a, b, c], 5)), ("home".into(), order(&[c, a], 9)), ("old".into(), order(&[], 7)), ("t".into(), order(&[a, b], 9))].into(),
            ..VaultPrefs::default()
        };
        let two = VaultPrefs {
            tag_orders: [("work".into(), order(&[c, b, a], 6)), ("home".into(), order(&[a, c], 8)), ("old".into(), order(&[b], 6)), ("t".into(), order(&[b, a], 9)), ("new".into(), order(&[b], 1))].into(),
            ..VaultPrefs::default()
        };
        let merged = both_ways(&one, &two);
        assert_eq!(merged.tag_order("work"), Some(vec![c, b, a]), "the later one, as a whole");
        assert_eq!(merged.tag_order("home"), Some(vec![c, a]), "each tag on its own");
        assert_eq!(merged.tag_order("old"), None, "a later removal");
        assert_eq!(merged.tag_order("new"), Some(vec![b]));
        let larger = order(&[b, a], 9).ids.max(order(&[a, b], 9).ids);
        assert_eq!(merged.tag_orders["t"].ids, larger, "at the same time, the larger order");
        // A removal at the same time as an order loses to it.
        let removed = VaultPrefs { tag_orders: [("work".into(), order(&[], 6))].into(), ..VaultPrefs::default() };
        assert_eq!(both_ways(&merged, &removed).tag_order("work"), Some(vec![c, b, a]));
    }

    #[test]
    fn tag_orders_move_with_a_rename_and_go_with_a_delete() {
        let [a, b, c, d] = ids(4)[..] else { unreachable!() };
        let mut prefs = VaultPrefs::default();
        for (path, ids) in [("Work", vec![a, b]), ("Work/Servers", vec![b]), ("Workshop", vec![c]), ("Job/Servers", vec![d])] {
            assert!(prefs.set_tag_order(path, &ids, 10));
        }
        assert!(prefs.move_tag_orders("work", "Job", 20));
        let shown = |prefs: &VaultPrefs| prefs.tag_orders.iter().filter(|(_, order)| order.is_live()).map(|(path, _)| (path.clone(), prefs.tag_order(path).unwrap())).collect::<Vec<_>>();
        // Job/Servers had its own: it keeps it.
        assert_eq!(shown(&prefs), [("job".into(), vec![a, b]), ("job/servers".into(), vec![d]), ("workshop".into(), vec![c])]);
        assert_eq!(prefs.tag_orders["work"], order(&[], 20));
        // Only the case: nothing moves.
        assert!(!prefs.move_tag_orders("job", "JOB", 21));
        // Under one of the tags that move: each lands where it goes.
        assert!(prefs.move_tag_orders("Job", "Job/Servers", 22));
        assert_eq!(shown(&prefs), [("job/servers".into(), vec![a, b]), ("job/servers/servers".into(), vec![d]), ("workshop".into(), vec![c])]);
        // Renamed to nothing: gone, the tags beside it kept.
        assert!(prefs.move_tag_orders("Job", "", 23));
        assert_eq!(shown(&prefs), [("workshop".into(), vec![c])]);
        assert!(!prefs.move_tag_orders("nothing", "x", 24));
    }

    #[test]
    fn settings_without_tag_orders_load_and_round_trip() {
        let old: VaultPrefs = serde_json::from_str(r#"{"made_tags":{"work":{"path":"Work","at":4}}}"#).unwrap();
        assert!(old.tag_orders.is_empty() && old.tag_order("work").is_none());
        assert!(!serde_json::to_string(&old).unwrap().contains("tag_orders"));
        let id = "0102030405060708090a0b0c0d0e0f10";
        let newer: VaultPrefs = serde_json::from_str(&format!(r#"{{"tag_orders":{{"work":{{"ids":["{id}"],"at":4}},"old":{{"ids":[],"at":2}}}}}}"#)).unwrap();
        assert_eq!(newer.tag_order("Work").map(|order| order[0].to_string()).as_deref(), Some(id));
        let json = serde_json::to_string(&newer).unwrap();
        assert!(json.contains(&format!(r#""work":{{"ids":["{id}"],"at":4}}"#)), "{json}");
        assert_eq!(serde_json::from_str::<VaultPrefs>(&json).unwrap(), newer);
    }

    #[test]
    fn the_favorites_order_is_set_and_merged_as_one_order() {
        let [a, b, c] = ids(3)[..] else { unreachable!() };
        let mut prefs = VaultPrefs::default();
        assert_eq!(prefs.favorites_order(), None);
        assert!(!prefs.set_favorites_order(&[], 1), "no order to take away");
        assert!(prefs.set_favorites_order(&[b, a, b, c], 10));
        assert_eq!(prefs.favorites_order(), Some(vec![b, a, c]), "repeats kept once");
        assert!(!prefs.set_favorites_order(&[b, a, c], 11), "the same: nothing");
        assert!(prefs.tag_orders.is_empty() && prefs.tag_order("").is_none(), "no tag's order");
        // A lagging clock still moves it forward.
        assert!(prefs.set_favorites_order(&[c, b, a], 5));
        assert_eq!(prefs.favorites_order, Some(order(&[c, b, a], 11)));
        assert!(prefs.set_favorites_order(&[], 12));
        assert_eq!((prefs.favorites_order(), prefs.favorites_order.clone()), (None, Some(order(&[], 12))), "a removal is kept");

        // Two devices: the later order wins as a whole, a later removal too, the same both ways.
        let one = VaultPrefs { favorites_order: Some(order(&[a, b, c], 5)), ..VaultPrefs::default() };
        let two = VaultPrefs { favorites_order: Some(order(&[c, a], 6)), ..VaultPrefs::default() };
        assert_eq!(both_ways(&one, &two).favorites_order(), Some(vec![c, a]));
        assert_eq!(both_ways(&one, &VaultPrefs::default()).favorites_order(), Some(vec![a, b, c]));
        let removed = VaultPrefs { favorites_order: Some(order(&[], 7)), ..VaultPrefs::default() };
        assert_eq!(both_ways(&two, &removed).favorites_order(), None);
        // At the same time the larger order (a removal loses).
        let tie = VaultPrefs { favorites_order: Some(order(&[], 6)), ..VaultPrefs::default() };
        assert_eq!(both_ways(&two, &tie).favorites_order(), Some(vec![c, a]));
        let other = VaultPrefs { favorites_order: Some(order(&[a, c], 6)), ..VaultPrefs::default() };
        let larger = std::cmp::max(order(&[a, c], 6).ids, order(&[c, a], 6).ids);
        assert_eq!(both_ways(&two, &other).favorites_order.map(|order| order.ids), Some(larger));

        // Settings without it load (and don't write it); with it they round-trip.
        let old: VaultPrefs = serde_json::from_str(r#"{"tag_orders":{}}"#).unwrap();
        assert!(old.favorites_order.is_none() && !serde_json::to_string(&old).unwrap().contains("favorites_order"));
        let json = serde_json::to_string(&one).unwrap();
        assert!(json.contains(r#""favorites_order":{"ids":["#), "{json}");
        assert_eq!(serde_json::from_str::<VaultPrefs>(&json).unwrap(), one);
    }

    #[test]
    fn the_history_and_templates_sync_between_two_vaults() {
        use keycove_crypto::{KdfParams, SecretBytes};
        let dir = tempfile::tempdir().unwrap();
        let password = SecretBytes::from_slice(b"pw");
        let (mut a, key) = crate::Vault::create_with(&dir.path().join("a"), &password, KdfParams::MINIMUM).unwrap();
        let before = a.sync_fingerprint();
        assert!(a.remember_generated("first").unwrap());
        assert_ne!(before, a.sync_fingerprint());
        assert!(!a.remember_generated("").unwrap());
        let bank = a.save_generator_template("Bank", &rules(16, "-_")).unwrap();
        let mut b = crate::Vault::join(&dir.path().join("b"), &a.export_snapshot().unwrap(), &password, &key).unwrap();
        let listed = b.generator_history();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].password.expose(), "first");
        assert_eq!(b.generator_templates()[0].id, bank);
        assert_eq!(b.generator_template_matching(&rules(16, "_-")), Some(bank.clone()));

        // Each records one; b removes a's and renames the template.
        assert!(a.remember_generated("from a").unwrap());
        assert!(b.remember_generated("from b").unwrap());
        assert!(b.forget_generated(&listed[0].id).unwrap());
        assert!(b.rename_generator_template(&bank, "Bank 2").unwrap());
        let from_a = a.export_snapshot().unwrap();
        let from_b = b.export_snapshot().unwrap();
        assert!(a.merge_snapshot(&from_b).unwrap().prefs_changed);
        assert!(b.merge_snapshot(&from_a).unwrap().prefs_changed);
        let passwords = |vault: &UnlockedVault| vault.generator_history().iter().map(|entry| entry.password.expose().to_owned()).collect::<Vec<_>>();
        let mut seen = passwords(&a);
        seen.sort();
        assert_eq!(seen, ["from a", "from b"]);
        assert_eq!(passwords(&b).len(), 2);
        assert_eq!(a.generator_templates()[0].name, "Bank 2");

        // Turning it off on one turns it off on the other, and clears it there.
        assert!(b.set_generator_history_hours(0).unwrap());
        assert!(a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap().prefs_changed);
        assert_eq!(a.generator_history_hours(), 0);
        assert!(a.generator_history().is_empty());
        assert!(a.prefs().generated.values().all(|entry| !entry.is_live()));
        assert!(!a.remember_generated("ignored").unwrap());
        assert!(a.delete_generator_template(&bank).unwrap());
        assert!(b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap().prefs_changed);
        assert!(b.generator_templates().is_empty());
        // Nothing new the second time.
        assert!(!a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap().prefs_changed);
        assert!(!a.prune_generated().unwrap());

        // A tag icon alone goes across, and says so.
        let before = b.sync_fingerprint();
        assert!(b.set_tag_icon("Work", Some("work")).unwrap());
        assert!(!b.set_tag_icon("WORK", Some("work")).unwrap());
        assert_ne!(before, b.sync_fingerprint());
        let report = a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap();
        assert!(report.prefs_changed && !report.changed_items());
        assert_eq!(a.tag_icon("work").as_deref(), Some("work"));
        assert!(a.set_tag_icon("work", None).unwrap());
        assert!(b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap().prefs_changed);
        assert!(b.tag_icons().is_empty());

        // A made tag alone too, and its deletion.
        let before = a.sync_fingerprint();
        assert!(a.create_tag("Travel/Visas").unwrap());
        assert!(!a.create_tag("travel").unwrap());
        assert_ne!(before, a.sync_fingerprint());
        let report = b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap();
        assert!(report.prefs_changed && !report.changed_items());
        assert_eq!(b.made_tags(), ["Travel/Visas"]);
        assert_eq!(crate::organize::delete_tag(&mut b, "Travel").unwrap(), 0);
        assert!(b.made_tags().is_empty());
        assert!(a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap().prefs_changed);
        assert!(a.made_tags().is_empty());
        assert!(!b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap().prefs_changed);

        // An excluded app alone too, its change and its removal.
        let before = b.sync_fingerprint();
        assert!(b.set_excluded_app("Com.Example.Bank", true, true, true).unwrap());
        assert!(!b.set_excluded_app("com.example.bank", true, true, true).unwrap());
        assert_ne!(before, b.sync_fingerprint());
        let report = a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap();
        assert!(report.prefs_changed && !report.changed_items());
        assert_eq!(a.excluded_apps(), [("com.example.bank".to_owned(), b.excluded_app("com.example.bank").unwrap())]);
        assert!(a.set_excluded_app("com.example.bank", false, true, false).unwrap());
        assert!(b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap().prefs_changed);
        assert_eq!(b.excluded_app("com.example.bank").map(|app| (app.save, app.bubble, app.fill)), Some((false, true, false)));
        assert!(b.remove_excluded_app("com.example.bank").unwrap());
        assert!(!b.remove_excluded_app("com.example.bank").unwrap());
        assert!(a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap().prefs_changed);
        assert!(a.excluded_apps().is_empty());
        assert!(!b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap().prefs_changed);
    }

    #[test]
    fn tag_orders_sync_keep_to_the_tag_and_follow_renames() {
        use crate::model::{ItemKind, Overview};
        use keycove_crypto::{KdfParams, SecretBytes};
        let dir = tempfile::tempdir().unwrap();
        let password = SecretBytes::from_slice(b"pw");
        let (mut a, key) = crate::Vault::create_with(&dir.path().join("a"), &password, KdfParams::MINIMUM).unwrap();
        let add = |vault: &mut UnlockedVault, title: &str, tags: &[&str]| {
            let mut overview = Overview::new(ItemKind::Note, title);
            overview.tags = tags.iter().map(|tag| (*tag).to_owned()).collect();
            vault.add_many(vec![(overview, crate::model::Details::default())]).unwrap()[0]
        };
        let one = add(&mut a, "one", &["Work"]);
        let two = add(&mut a, "two", &["Work/Servers"]);
        let three = add(&mut a, "three", &["Work"]);
        let other = add(&mut a, "other", &["Home"]);
        assert_eq!(a.tag_order("work"), None);
        // Ids not in the tag are left out; the tags under it count.
        assert!(a.set_tag_order("Work", &[three, other, one, two]).unwrap());
        assert_eq!(a.tag_order("WORK"), Some(vec![three, one, two]));
        assert!(!a.set_tag_order("work", &[three, one, two]).unwrap());
        assert!(!a.set_tag_order("Home", &[one]).unwrap(), "none in the tag: nothing to take away");

        // It goes across alone, and says so.
        let mut b = crate::Vault::join(&dir.path().join("b"), &a.export_snapshot().unwrap(), &password, &key).unwrap();
        assert_eq!(b.tag_order("Work"), Some(vec![three, one, two]));
        let before = b.sync_fingerprint();
        assert!(b.set_tag_order("Work", &[two, three, one]).unwrap());
        assert_ne!(before, b.sync_fingerprint());
        let report = a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap();
        assert!(report.prefs_changed && !report.changed_items());
        assert_eq!(a.tag_order("work"), Some(vec![two, three, one]));
        // The list in the custom order; another sort or category ignores it.
        use crate::listing::{CardFilter, Category, Query, Sort, list_vault};
        let work = Category::Tag("Work".into());
        assert_eq!(list_vault(&a, &work, &Query::default(), Sort::Custom, CardFilter::All), [two, three, one]);
        assert_eq!(list_vault(&a, &work, &Query::parse("t"), Sort::Custom, CardFilter::All), [two, three]);
        assert_eq!(list_vault(&a, &work, &Query::default(), Sort::Name, CardFilter::All), [one, three, two]);
        assert_eq!(list_vault(&a, &Category::Tag("Work/Servers".into()), &Query::default(), Sort::Custom, CardFilter::All), [two]);

        // An item that leaves the tag is no longer read back.
        a.edit_overview(two, |overview| overview.tags.clear()).unwrap();
        assert_eq!(a.tag_order("work"), Some(vec![three, one]));

        // Renaming the tag carries the order; deleting it drops it.
        crate::organize::rename_tag(&mut a, "Work", "Job").unwrap();
        assert_eq!(a.tag_order("work"), None);
        assert_eq!(a.tag_order("Job"), Some(vec![three, one]));
        crate::organize::delete_tag(&mut a, "job").unwrap();
        assert_eq!(a.tag_order("Job"), None);
        assert!(a.prefs().tag_orders.values().all(|order| !order.is_live()));
        // No ids left: the order is taken away.
        crate::organize::add_tag(&mut a, &[other], "Home").unwrap();
        assert!(a.set_tag_order("Home", &[other]).unwrap());
        assert!(a.set_tag_order("Home", &[]).unwrap());
        assert_eq!(a.tag_order("home"), None);
    }

    #[test]
    fn the_favorites_order_syncs_and_keeps_to_favorites() {
        use crate::listing::{CardFilter, Category, Query, Sort, list_vault};
        use crate::model::{ItemKind, Overview};
        use keycove_crypto::{KdfParams, SecretBytes};
        let dir = tempfile::tempdir().unwrap();
        let password = SecretBytes::from_slice(b"pw");
        let (mut a, key) = crate::Vault::create_with(&dir.path().join("a"), &password, KdfParams::MINIMUM).unwrap();
        let add = |vault: &mut UnlockedVault, title: &str, favorite: bool| {
            let mut overview = Overview::new(ItemKind::Note, title);
            overview.favorite = favorite;
            vault.add_many(vec![(overview, crate::model::Details::default())]).unwrap()[0]
        };
        let one = add(&mut a, "one", true);
        let two = add(&mut a, "two", true);
        let three = add(&mut a, "three", true);
        let plain = add(&mut a, "plain", false);
        let favorites = Category::Favorites;
        assert_eq!((a.favorites_order(), a.list_order(&favorites)), (None, None));
        // No order yet: custom lists as last changed.
        let listed = |vault: &UnlockedVault, sort: Sort| list_vault(vault, &favorites, &Query::default(), sort, CardFilter::All);
        assert_eq!(listed(&a, Sort::Custom), listed(&a, Sort::Changed));

        // Ids not favorite are left out; the generic calls are the same thing.
        assert!(a.set_list_order(&favorites, &[three, plain, one]).unwrap());
        assert_eq!(a.favorites_order(), Some(vec![three, one]));
        assert_eq!(a.list_order(&favorites), Some(vec![three, one]));
        assert!(!a.set_favorites_order(&[three, one]).unwrap());
        assert!(!a.set_list_order(&Category::All, &[one]).unwrap(), "All has no order");
        assert_eq!(a.list_order(&Category::All), None);
        assert_eq!(a.list_order(&Category::Tag("Work".into())), None);
        // Placed first, the rest after them.
        assert_eq!(listed(&a, Sort::Custom), [three, one, two]);
        assert_eq!(list_vault(&a, &favorites, &Query::parse("t"), Sort::Custom, CardFilter::All), [three, two]);
        assert_eq!(listed(&a, Sort::Name), [one, three, two]);
        // A tag's custom order and the Favorites order are apart; other lists have none.
        assert_eq!(a.tag_order("favorites"), None);
        let all = |sort: Sort| list_vault(&a, &Category::All, &Query::default(), sort, CardFilter::All);
        assert_eq!(all(Sort::Custom), all(Sort::Changed));

        // It goes across alone, and says so; a later change comes back.
        let mut b = crate::Vault::join(&dir.path().join("b"), &a.export_snapshot().unwrap(), &password, &key).unwrap();
        assert_eq!(b.favorites_order(), Some(vec![three, one]));
        let before = b.sync_fingerprint();
        assert!(b.set_favorites_order(&[two, three, one]).unwrap());
        assert_ne!(before, b.sync_fingerprint());
        let report = a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap();
        assert!(report.prefs_changed && !report.changed_items());
        assert_eq!(a.favorites_order(), Some(vec![two, three, one]));
        assert_eq!(listed(&a, Sort::Custom), [two, three, one]);

        // An item no longer favorite is no longer read back, nor listed.
        a.edit_overview(three, |overview| overview.favorite = false).unwrap();
        assert_eq!(a.favorites_order(), Some(vec![two, one]));
        assert_eq!(listed(&a, Sort::Custom), [two, one]);
        // No favorite left of it: no order (Favorites opens in another sort).
        a.edit_overview(two, |overview| overview.favorite = false).unwrap();
        a.edit_overview(one, |overview| overview.favorite = false).unwrap();
        assert_eq!(a.favorites_order(), None);
        // No ids left takes it away.
        a.edit_overview(one, |overview| overview.favorite = true).unwrap();
        assert!(a.set_favorites_order(&[one]).unwrap());
        assert!(a.set_list_order(&favorites, &[]).unwrap());
        assert_eq!(a.favorites_order(), None);
        assert!(a.prefs().favorites_order.as_ref().is_some_and(|order| order.ids.is_empty()), "kept as a removal");
    }

    #[test]
    fn tag_colors_sync_between_two_vaults_and_follow_renames() {
        use keycove_crypto::{KdfParams, SecretBytes};
        let dir = tempfile::tempdir().unwrap();
        let password = SecretBytes::from_slice(b"pw");
        let (mut a, key) = crate::Vault::create_with(&dir.path().join("a"), &password, KdfParams::MINIMUM).unwrap();
        assert!(a.create_tag("Work/Servers").unwrap());
        let mut b = crate::Vault::join(&dir.path().join("b"), &a.export_snapshot().unwrap(), &password, &key).unwrap();

        // A colour alone goes across, and says so.
        let before = b.sync_fingerprint();
        assert!(b.set_tag_color("Work", Some("teal_v2")).is_ok_and(|changed| !changed), "unknown ids are ignored");
        assert!(b.set_tag_color("Work", Some("cyan")).unwrap());
        assert_ne!(before, b.sync_fingerprint());
        let report = a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap();
        assert!(report.prefs_changed && !report.changed_items());
        assert_eq!(a.tag_color("work").as_deref(), Some("cyan"));

        // Both change it: the later one wins on both, whichever merges first.
        assert!(a.set_tag_color("work", Some("red")).unwrap());
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(b.set_tag_color("work", Some("indigo")).unwrap());
        let (from_a, from_b) = (a.export_snapshot().unwrap(), b.export_snapshot().unwrap());
        a.merge_snapshot(&from_b).unwrap();
        b.merge_snapshot(&from_a).unwrap();
        assert_eq!((a.tag_color("work"), b.tag_color("work")), (Some("indigo".into()), Some("indigo".into())));

        // A rename on one carries it there and here; taking it away goes across too.
        crate::organize::rename_tag(&mut a, "Work", "Job").unwrap();
        assert!(b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap().prefs_changed);
        assert_eq!((b.tag_color("work"), b.tag_color("job").as_deref()), (None, Some("indigo")));
        assert!(b.set_tag_color("job", None).unwrap());
        assert!(a.merge_snapshot(&b.export_snapshot().unwrap()).unwrap().prefs_changed);
        assert!(a.tag_colors().is_empty());
        assert!(!b.merge_snapshot(&a.export_snapshot().unwrap()).unwrap().prefs_changed);
    }
}
