// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Item lists and category counts from `keycove_core::listing`. Whole lists cross the FFI at once.

use crate::{Item, Result, item_of, organize::TagNode, with_vault};
use keycove_core::listing::{self, CardFilter, Category, Query, Sort};
use keycove_core::{ItemId, ItemKind};
use std::collections::HashMap;

/// List query. Unknown keys fall back to the defaults (All, `used`, `all`).
#[derive(Debug, Clone, uniffi::Record)]
pub struct ListFilter {
    /// `all`, `fav`, `otp`, `kind:<kind>`, `tag:<path>` (includes subtags), `archive`, `trash`.
    /// Also accepts `favorites`, `codes` or a bare kind.
    pub category: String,
    /// Every word must match.
    pub query: String,
    /// `used`, `changed`, `name` (A–Z), `custom` (a tag's or `fav`'s `list_order`, unplaced items
    /// after, last changed first; elsewhere same as `changed`).
    pub sort: String,
    /// `all`, `credit`, `debit`, `virtual`. Cards category only.
    pub card_filter: String,
    /// Keeps the first N, e.g. for "recently used".
    pub limit: Option<u32>,
}

/// Home screen counts, computed in one pass.
#[derive(Debug, Clone, uniffi::Record)]
pub struct HomeCounts {
    /// By category key: `all`, `fav`, `otp`, `archive`, `trash`, `kind:<kind>` (0 when none).
    pub counts: HashMap<String, u32>,
    /// Non-empty everyday categories in app order (`kind:login`, `otp`, `kind:passkey`, …).
    /// All and Favorites are always shown and not included.
    pub everyday: Vec<String>,
    /// Non-empty technical kinds, in order.
    pub technical: Vec<String>,
    /// Items of the locked section, excluded from every count above.
    pub locked: u32,
    /// Tags in use as a tree with counts and icons (as `tag_tree`).
    pub tags: Vec<TagNode>,
}

/// Every category in app order, empty or not.
#[derive(Debug, Clone, uniffi::Record)]
pub struct CategoryOrder {
    pub everyday: Vec<String>,
    pub technical: Vec<String>,
}

fn keys(categories: Vec<Category>) -> Vec<String> {
    categories.iter().map(Category::key).collect()
}

/// The items a list shows, in order. Never includes a locked section's items.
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

/// Every category in the desktop sidebar's order.
#[uniffi::export]
pub fn category_order() -> CategoryOrder {
    CategoryOrder { everyday: keys(listing::everyday_order()), technical: keys(listing::technical_order()) }
}

/// Normalizes a category key (`favorites` → `fav`, `login` → `kind:login`); `all` if unknown.
#[uniffi::export]
pub fn normalize_category(category: String) -> String {
    Category::from_key(&category).unwrap_or(Category::All).key()
}

/// Whether a search matches these texts, like [`list_items`]: every word, ignoring case, Turkish
/// i's and accents. For lists already on screen; call at most once per row.
#[uniffi::export]
pub fn query_matches(query: String, fields: Vec<String>) -> bool {
    Query::parse(&query).matches_fields(&fields)
}

/// The `ids` a search matches, in order, in one call.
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

/// A list row after grouping by site: one item (`site` is `None`) or one site's logins.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SiteGroup {
    /// Registrable domain, as `Item::site`.
    pub site: Option<String>,
    /// The logins' shared title ("Kick"), else the site; an item's own title.
    pub name: String,
    /// By `Item::site_rank`, unranked after in list order.
    pub items: Vec<Item>,
}

/// Groups a list by site in place of its first login (`keycove_core::group_by_site`). With
/// `keep_single` a one-login site is still a group (phones open every site on its own screen).
#[uniffi::export]
pub fn group_by_site(items: Vec<Item>, keep_single: bool) -> Vec<SiteGroup> {
    keycove_core::model::group_by_site_with(items, |item| item.site.clone(), keep_single)
        .into_iter()
        .map(|row| match row {
            keycove_core::SiteRow::One(item) => SiteGroup { site: None, name: item.title.clone(), items: vec![item] },
            keycove_core::SiteRow::Site { site, mut members } => {
                // Stable sort keeps unranked items in list order.
                members.sort_by_key(|item| item.site_rank.unwrap_or(u32::MAX));
                let name = keycove_core::model::site_group_name(&site, members.iter().map(|item| item.title.as_str()));
                SiteGroup { site: Some(site), name, items: members }
            }
        })
        .collect()
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CardGroup {
    /// The bank as first spelled (trimmed); empty for cards without one: show "Other".
    pub name: String,
    pub items: Vec<crate::Item>,
}

/// Groups cards by bank (`keycove_core::listing::group_by_issuer`): case-insensitive, A–Z, no bank
/// last; each group keeps the given order.
#[uniffi::export]
pub fn group_cards(items: Vec<crate::Item>) -> Vec<CardGroup> {
    keycove_core::listing::group_by_issuer(items, |item| item.card.as_ref().and_then(|card| card.issuer.clone()))
        .into_iter()
        .map(|(name, items)| CardGroup { name, items })
        .collect()
}

/// Monogram and fast-scroll letter: first letter or digit, uppercase; `None` (show `#`) if none.
#[uniffi::export]
pub fn initial(title: String) -> Option<String> {
    keycove_core::listing::initial(&title)
}

/// Tile colour `0xRRGGBB` for non-items; unknown `kind` uses the title's colour. Items carry
/// `Item::tile_color`.
#[uniffi::export]
pub fn tile_color(kind: String, title: String) -> u32 {
    let kind = crate::catalog::ALL_KINDS.into_iter().find(|known| known.key() == kind).unwrap_or(keycove_core::ItemKind::Other);
    keycove_core::tint::tile_color(kind, &title)
}
