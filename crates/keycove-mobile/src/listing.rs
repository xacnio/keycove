//! The phones' item lists: a category's items, searched and sorted, and how many each category
//! holds, from the core (`keycove_core::listing`) so they show what the desktop shows. Whole
//! lists cross at once: a list asks once per keystroke, not once per row.

use crate::{Item, Result, item_of, organize::TagNode, with_vault};
use keycove_core::listing::{self, CardFilter, Category, Query, Sort};
use keycove_core::{ItemId, ItemKind};
use std::collections::HashMap;

/// What a list shows. Every field takes the keys the apps already keep; an unknown key falls
/// back to the default (All, `used`, `all`).
#[derive(Debug, Clone, uniffi::Record)]
pub struct ListFilter {
    /// `all`, `fav`, `otp`, `kind:<kind>` (`kind:ssh_key`), `tag:<path>` (`tag:Work/Servers`,
    /// takes the tags under it), `archive`, `trash`. Also `favorites`, `codes` or a bare kind.
    pub category: String,
    /// What was typed in the search field. Every word must be found.
    pub query: String,
    /// `used` (last used first), `changed` (last changed first), `name` (A–Z), `custom` (in a
    /// tag or in `fav`: the list's custom order, `list_order`; the items not placed yet after the
    /// placed ones, last changed first; a list without one, or any other list, as `changed`).
    pub sort: String,
    /// `all`, `credit`, `debit`, `virtual`. Narrows the cards category only.
    pub card_filter: String,
    /// At most this many (the first ones), for a short list such as "recently used".
    pub limit: Option<u32>,
}

/// How many items each place of home holds, counted in one pass.
#[derive(Debug, Clone, uniffi::Record)]
pub struct HomeCounts {
    /// By category key: `all`, `fav`, `otp`, `archive`, `trash` and `kind:<kind>` for every kind
    /// (0 when none). Tags are in [`HomeCounts::tags`].
    pub counts: HashMap<String, u32>,
    /// The everyday categories that have items, in the order every app lists them: `kind:login`,
    /// `otp`, `kind:passkey`, `kind:card`, `kind:identity`, `kind:note`, `kind:document`,
    /// `kind:other`. All and Favorites always have a place and are not among them.
    pub everyday: Vec<String>,
    /// The technical kinds that have items, in order (`kind:server`, `kind:ssh_key`, …).
    pub technical: Vec<String>,
    /// The protected section's items while it is locked: listed nowhere, counted nowhere above.
    pub locked: u32,
    /// The tags in use, as a tree, each with its count and icon (as `tag_tree`).
    pub tags: Vec<TagNode>,
}

/// Every category in the order the apps list them, whether or not it has items.
#[derive(Debug, Clone, uniffi::Record)]
pub struct CategoryOrder {
    pub everyday: Vec<String>,
    pub technical: Vec<String>,
}

fn keys(categories: Vec<Category>) -> Vec<String> {
    categories.iter().map(Category::key).collect()
}

/// The items a list shows, in order. Items of a locked protected section are never among them.
#[uniffi::export]
pub fn list_items(filter: ListFilter) -> Result<Vec<Item>> {
    let category = Category::from_key(&filter.category).unwrap_or(Category::All);
    let query = Query::parse(&filter.query);
    let sort = Sort::from_key(&filter.sort).unwrap_or_default();
    let cards = CardFilter::from_key(&filter.card_filter).unwrap_or_default();
    let limit = filter.limit.map_or(usize::MAX, |limit| limit as usize);
    with_vault(|vault| {
        let ids = listing::list_vault(vault, &category, &query, sort, cards);
        Ok(ids
            .into_iter()
            .take(limit)
            .filter_map(|id| vault.entry(id).map(|entry| item_of(id, &entry.overview)))
            .collect())
    })
}

/// How many items each category holds, which ones home shows, and the tag tree.
#[uniffi::export]
pub fn home_counts() -> Result<HomeCounts> {
    with_vault(|vault| {
        let counts = listing::vault_counts(vault);
        let mut by_key: HashMap<String, u32> = HashMap::new();
        let fixed = [Category::All, Category::Favorites, Category::Authenticator, Category::Archive, Category::Trash];
        for category in fixed.into_iter().chain(ItemKind::ALL.into_iter().map(Category::Kind)) {
            by_key.insert(category.key(), counts.of(&category) as u32);
        }
        let (everyday, technical) = counts.present();
        Ok(HomeCounts {
            counts: by_key,
            everyday: keys(everyday),
            technical: keys(technical),
            locked: counts.locked_total() as u32,
            tags: counts.tags.into_iter().map(TagNode::from).collect(),
        })
    })
}

/// Every category in the order the apps list them (the desktop sidebar's).
#[uniffi::export]
pub fn category_order() -> CategoryOrder {
    CategoryOrder { everyday: keys(listing::everyday_order()), technical: keys(listing::technical_order()) }
}

/// A category key as the apps keep it (`favorites` → `fav`, `login` → `kind:login`, a tag's
/// levels trimmed); `all` for a key that names nothing.
#[uniffi::export]
pub fn normalize_category(category: String) -> String {
    Category::from_key(&category).unwrap_or(Category::All).key()
}

/// Whether a search matches these texts, as [`list_items`] matches items: every word somewhere,
/// case, Turkish i's and accents ignored. For a list that is already on screen and isn't a
/// category (a site's logins, a picker); check a whole list with one call per row at most.
#[uniffi::export]
pub fn query_matches(query: String, fields: Vec<String>) -> bool {
    Query::parse(&query).matches_fields(&fields)
}

/// The ids of the items among `ids` that a search matches, in their order: filters a list on
/// screen in one call.
#[uniffi::export]
pub fn filter_items(ids: Vec<String>, query: String) -> Result<Vec<String>> {
    let query = Query::parse(&query);
    if query.is_empty() {
        return Ok(ids);
    }
    with_vault(|vault| {
        Ok(ids
            .into_iter()
            .filter(|id| {
                crate::parse_id(id)
                    .ok()
                    .and_then(|id: ItemId| vault.entry(id))
                    .is_some_and(|entry| !entry.locked && query.matches(&entry.overview))
            })
            .collect())
    })
}

/// A list row once a site's logins are put together: one item on its own (`site` is `None`), or
/// the logins of one site.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SiteGroup {
    /// The site (registrable domain, as `Item::site`); `None` for an item on its own.
    pub site: Option<String>,
    /// What the row says: the logins' shared title ("Kick"), else the site; an item's own title.
    pub name: String,
    /// The site's logins in the order put in (`Item::site_rank`; unranked ones after, in the
    /// list's order), or the one item.
    pub items: Vec<Item>,
}

/// Puts a list's items together by site, keeping its order: a site's group sits where its first
/// login was (`keycove_core::group_by_site`). With `keep_single` a site with one login is a group
/// too (the phones open every site on its own screen); without, it stays a plain row, as on the
/// desktop.
#[uniffi::export]
pub fn group_by_site(items: Vec<Item>, keep_single: bool) -> Vec<SiteGroup> {
    keycove_core::model::group_by_site_with(items, |item| item.site.clone(), keep_single)
        .into_iter()
        .map(|row| match row {
            keycove_core::SiteRow::One(item) => SiteGroup { site: None, name: item.title.clone(), items: vec![item] },
            keycove_core::SiteRow::Site { site, mut members } => {
                // Stable: the unranked keep the list's order after the ranked ones.
                members.sort_by_key(|item| item.site_rank.unwrap_or(u32::MAX));
                let name = keycove_core::model::site_group_name(&site, members.iter().map(|item| item.title.as_str()));
                SiteGroup { site: Some(site), name, items: members }
            }
        })
        .collect()
}

/// Cards of one bank, as the card list groups them.
#[derive(Debug, Clone, uniffi::Record)]
pub struct CardGroup {
    /// The bank as first spelled (trimmed); empty for cards without one: show "Other".
    pub name: String,
    /// In the order given.
    pub items: Vec<crate::Item>,
}

/// Cards grouped by bank (`keycove_core::listing::group_by_issuer`): names trimmed and compared
/// in any case, banks A–Z, cards without one last; each group keeps the order given.
#[uniffi::export]
pub fn group_cards(items: Vec<crate::Item>) -> Vec<CardGroup> {
    keycove_core::listing::group_by_issuer(items, |item| item.card.as_ref().and_then(|card| card.issuer.clone()))
        .into_iter()
        .map(|(name, items)| CardGroup { name, items })
        .collect()
}

/// The letter of a title's monogram and of the fast scroller's index: its first letter or digit,
/// uppercase; `None` when it has none (show `#`).
#[uniffi::export]
pub fn initial(title: String) -> Option<String> {
    keycove_core::listing::initial(&title)
}

/// The colour of a letter tile, `0xRRGGBB` (`keycove_core::tint::tile_color`), for something
/// that isn't an [`crate::Item`]: `kind` as `Item::kind` (unknown kinds take the title's colour).
/// Items carry it as `Item::tile_color`.
#[uniffi::export]
pub fn tile_color(kind: String, title: String) -> u32 {
    let kind = crate::catalog::ALL_KINDS.into_iter().find(|known| known.key() == kind).unwrap_or(keycove_core::ItemKind::Other);
    keycove_core::tint::tile_color(kind, &title)
}
