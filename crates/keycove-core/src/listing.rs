// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Item lists shared by every app: category membership, search, sort order and counts.
//! Search needs every word, folded. Secrets and notes are never searched (not decrypted for lists).

use keycove_i18n::t;
use crate::ItemId;
use crate::cards::{self, Kind, Network};
use crate::model::{ItemKind, Overview};
use crate::organize::{self, TagNode};
use crate::vault::Entry;
use std::cmp::Reverse;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Category {
    All,
    Favorites,
    Kind(ItemKind),
    /// Every item with a one-time code, and every authenticator item.
    Authenticator,
    /// Items with this tag or one under it (`Work` takes `Work/Servers`).
    Tag(String),
    Archive,
    Trash,
}

impl Category {
    /// Stored key: `all`, `fav`, `otp`, `kind:<kind key>`, `tag:<path>`, `archive`, `trash`.
    pub fn key(&self) -> String {
        match self {
            Category::All => "all".into(),
            Category::Favorites => "fav".into(),
            Category::Kind(kind) => format!("kind:{}", kind.key()),
            Category::Authenticator => "otp".into(),
            Category::Tag(tag) => format!("tag:{tag}"),
            Category::Archive => "archive".into(),
            Category::Trash => "trash".into(),
        }
    }

    /// Also accepts `favorites`, `codes`, a bare kind key and "" for All. `None` otherwise.
    pub fn from_key(key: &str) -> Option<Category> {
        let key = key.trim();
        if let Some(kind) = key.strip_prefix("kind:") {
            return ItemKind::from_key(kind).map(Category::Kind);
        }
        if let Some(tag) = key.strip_prefix("tag:") {
            let tag = organize::clean_tag(tag);
            return (!tag.is_empty()).then_some(Category::Tag(tag));
        }
        Some(match key {
            "" | "all" => Category::All,
            "fav" | "favorites" => Category::Favorites,
            "otp" | "codes" | "authenticator" => Category::Authenticator,
            "archive" => Category::Archive,
            "trash" => Category::Trash,
            other => Category::Kind(ItemKind::from_key(other)?),
        })
    }

    /// Ignores the protected section (see [`list`]).
    pub fn takes(&self, overview: &Overview) -> bool {
        match self {
            Category::Trash => overview.trashed,
            _ if overview.trashed => false,
            Category::Archive => overview.archived(),
            _ if overview.archived() => false,
            Category::All => true,
            Category::Favorites => overview.favorite,
            Category::Kind(kind) => overview.kind == *kind,
            Category::Authenticator => is_authenticator(overview),
            Category::Tag(tag) => organize::has_tag(&overview.tags, tag),
        }
    }

    /// Favorites and tag lists can be dragged into a custom order ([`Sort::Custom`]).
    pub fn orderable(&self) -> bool {
        matches!(self, Category::Favorites | Category::Tag(_))
    }

    /// [`Sort::IN_TAG`] when [`Category::orderable`], else [`Sort::ALL`].
    pub fn sorts(&self) -> &'static [Sort] {
        if self.orderable() { &Sort::IN_TAG } else { &Sort::ALL }
    }
}

fn is_authenticator(overview: &Overview) -> bool {
    overview.has_totp || overview.kind == ItemKind::Authenticator
}

/// Shared order, after All and Favorites.
pub fn everyday_order() -> Vec<Category> {
    vec![
        Category::Kind(ItemKind::Login),
        Category::Authenticator,
        Category::Kind(ItemKind::Passkey),
        Category::Kind(ItemKind::Card),
        Category::Kind(ItemKind::Identity),
        Category::Kind(ItemKind::Note),
        Category::Kind(ItemKind::Wifi),
        Category::Kind(ItemKind::Document),
        Category::Kind(ItemKind::Other),
    ]
}

/// Shared order ([`crate::kinds::TECHNICAL`]).
pub fn technical_order() -> Vec<Category> {
    crate::kinds::TECHNICAL.into_iter().map(Category::Kind).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Sort {
    /// Last used first; never-used items count from their last change.
    #[default]
    Used,
    Changed,
    /// Title A–Z, then subtitle.
    Name,
    /// User order in tags and Favorites ([`custom_order`]). [`list`] alone sorts it as
    /// [`Sort::Changed`]; [`list_vault`] applies the saved order.
    Custom,
}

impl Sort {
    pub const ALL: [Sort; 3] = [Sort::Used, Sort::Changed, Sort::Name];

    /// [`Sort::ALL`] plus the custom order.
    pub const IN_TAG: [Sort; 4] = [Sort::Used, Sort::Changed, Sort::Name, Sort::Custom];

    pub fn key(self) -> &'static str {
        match self {
            Sort::Used => "used",
            Sort::Changed => "changed",
            Sort::Name => "name",
            Sort::Custom => "custom",
        }
    }

    /// Also accepts the desktop's legacy `recent`. `None` otherwise.
    pub fn from_key(key: &str) -> Option<Sort> {
        match key.trim() {
            "recent" => Some(Sort::Used),
            key => Self::IN_TAG.into_iter().find(|sort| sort.key() == key),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Sort::Used => t("Recently used"),
            Sort::Changed => t("Recently changed"),
            Sort::Name => "A–Z",
            Sort::Custom => t("Custom order"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CardFilter {
    #[default]
    All,
    Credit,
    Debit,
    /// Number-only cards, no plastic.
    Virtual,
}

impl CardFilter {
    pub const ALL: [CardFilter; 4] = [CardFilter::All, CardFilter::Credit, CardFilter::Debit, CardFilter::Virtual];

    pub fn key(self) -> &'static str {
        match self {
            CardFilter::All => "all",
            CardFilter::Credit => "credit",
            CardFilter::Debit => "debit",
            CardFilter::Virtual => "virtual",
        }
    }

    pub fn from_key(key: &str) -> Option<CardFilter> {
        let key = key.trim();
        Self::ALL.into_iter().find(|filter| filter.key() == key)
    }

    pub fn label(self) -> &'static str {
        t(self.label_key())
    }

    /// English label, the same in every language (used in desktop element ids).
    pub fn label_key(self) -> &'static str {
        match self {
            CardFilter::All => "All",
            CardFilter::Credit => "Credit",
            CardFilter::Debit => "Debit",
            CardFilter::Virtual => "Virtual",
        }
    }

    /// Cards with no recorded kind show only under All.
    pub fn keeps(self, overview: &Overview) -> bool {
        match self {
            CardFilter::All => true,
            CardFilter::Credit => matches!(cards::stamped_kind(&overview.extra), Some(Kind::Credit | Kind::Charge)),
            CardFilter::Debit => matches!(cards::stamped_kind(&overview.extra), Some(Kind::Debit | Kind::Prepaid)),
            CardFilter::Virtual => cards::stamped_virtual(&overview.extra) == Some(true),
        }
    }
}

/// Lowercase with Turkish i's and common accents folded: `İ`, `ı`, `I` → `i`; `ş` → `s`; `é` → `e`.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    push_folded(&mut out, text);
    out
}

fn push_folded(out: &mut String, text: &str) {
    for c in text.chars() {
        if c.is_ascii() {
            out.push(c.to_ascii_lowercase());
            continue;
        }
        let plain = match c {
            'İ' | 'ı' | 'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'Ş' | 'ş' | 'ß' => 's',
            'Ğ' | 'ğ' => 'g',
            'Ç' | 'ç' => 'c',
            'Ö' | 'ö' | 'ó' | 'ò' | 'ô' | 'õ' | 'ø' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ø' => 'o',
            'Ü' | 'ü' | 'ú' | 'ù' | 'û' | 'Ú' | 'Ù' | 'Û' => 'u',
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'Á' | 'À' | 'Â' | 'Ä' | 'Ã' | 'Å' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'ñ' | 'Ñ' => 'n',
            // The dot `İ` lowercases to in other code.
            '\u{307}' => continue,
            other => {
                out.extend(other.to_lowercase().filter(|c| *c != '\u{307}'));
                continue;
            }
        };
        out.push(plain);
    }
}

/// Monogram letter: first letter or digit, uppercase (`ımap` → `I`, `@home` → `H`). `None` if none.
pub fn initial(title: &str) -> Option<String> {
    let first = title.chars().find(|c| c.is_alphanumeric())?;
    first.to_uppercase().next().map(String::from)
}

/// Groups by trimmed, case-insensitive bank name (first spelling shown), banks A–Z, no bank last
/// under "". Each group keeps input order.
pub fn group_by_issuer<T>(items: impl IntoIterator<Item = T>, issuer: impl Fn(&T) -> Option<String>) -> Vec<(String, Vec<T>)> {
    let mut groups: Vec<(String, String, Vec<T>)> = Vec::new();
    for item in items {
        let name = issuer(&item).map(|name| name.trim().to_owned()).unwrap_or_default();
        let key = fold(&name);
        match groups.iter_mut().find(|(known, _, _)| *known == key) {
            Some((_, _, members)) => members.push(item),
            None => groups.push((key, name, vec![item])),
        }
    }
    groups.sort_by(|a, b| (a.0.is_empty(), &a.0).cmp(&(b.0.is_empty(), &b.0)));
    groups.into_iter().map(|(_, name, members)| (name, members)).collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Query {
    words: Vec<String>,
}

impl Query {
    /// Any whitespace splits words.
    pub fn parse(text: &str) -> Query {
        Query { words: text.split_whitespace().map(fold).filter(|word| !word.is_empty()).collect() }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    pub fn matches(&self, overview: &Overview) -> bool {
        if self.words.is_empty() {
            return true;
        }
        let mut haystack = String::with_capacity(160);
        search_text(overview, &mut haystack);
        self.found_in(&haystack)
    }

    /// For lists that aren't vault items (a site's group, a picker).
    pub fn matches_fields<S: AsRef<str>>(&self, fields: &[S]) -> bool {
        if self.words.is_empty() {
            return true;
        }
        let mut haystack = String::new();
        for field in fields {
            push_folded(&mut haystack, field.as_ref());
            haystack.push('\n');
        }
        self.found_in(&haystack)
    }

    fn found_in(&self, haystack: &str) -> bool {
        // Words hold no whitespace, so one never runs from one field into the next.
        self.words.iter().all(|word| haystack.contains(word.as_str()))
    }
}

/// Folded, one field per line.
fn search_text(overview: &Overview, out: &mut String) {
    let mut add = |text: &str| {
        if !text.is_empty() {
            push_folded(out, text);
            out.push('\n');
        }
    };
    add(&overview.title);
    add(&overview.subtitle);
    for url in &overview.urls {
        add(url);
    }
    for tag in &overview.tags {
        add(tag);
    }
    for link in &overview.apps {
        add(&link.id);
        add(&link.name);
        add(&link.title);
    }
    if overview.kind == ItemKind::Card {
        let text = |key: &str| overview.extra.get(key).and_then(serde_json::Value::as_str);
        if let Some(issuer) = text(cards::ISSUER_KEY) {
            add(issuer);
        }
        if let Some(network) = text(cards::NETWORK_KEY) {
            add(network);
            // `amex` finds American Express.
            if let Some(network) = Network::parse(network) {
                add(network.key());
            }
        }
    }
}

/// Items of `category` matching `query`, sorted. Locked protected-section items are never listed.
pub fn list(entries: &[Entry], category: &Category, query: &Query, sort: Sort, cards: CardFilter) -> Vec<ItemId> {
    let narrow_cards = *category == Category::Kind(ItemKind::Card) && cards != CardFilter::All;
    let mut kept: Vec<&Entry> = entries
        .iter()
        .filter(|entry| {
            let overview = &entry.overview;
            !entry.locked
                && category.takes(overview)
                && (!narrow_cards || cards.keeps(overview))
                && query.matches(overview)
        })
        .collect();
    sort_entries(&mut kept, sort);
    kept.into_iter().map(|entry| entry.id).collect()
}

/// [`list`] with the vault's saved custom order for [`Sort::Custom`]. What the apps call.
pub fn list_vault(vault: &crate::vault::UnlockedVault, category: &Category, query: &Query, sort: Sort, cards: CardFilter) -> Vec<ItemId> {
    let ids = list(vault.entries(), category, query, sort, cards);
    if sort != Sort::Custom {
        return ids;
    }
    // `custom_order` skips ids no longer in the list.
    let order = match category {
        Category::Tag(tag) => vault.prefs().tag_order(tag),
        Category::Favorites => vault.prefs().favorites_order(),
        _ => None,
    };
    match order {
        Some(order) => custom_order(ids, &order),
        None => ids,
    }
}

/// Ids in `order` first, in that order, then the rest as they came. Unknown ids in `order` are
/// ignored.
pub fn custom_order<T: Eq + std::hash::Hash + Clone>(ids: Vec<T>, order: &[T]) -> Vec<T> {
    let listed: std::collections::HashSet<&T> = ids.iter().collect();
    let mut placed: std::collections::HashSet<&T> = std::collections::HashSet::new();
    let mut out: Vec<T> = order.iter().filter(|id| listed.contains(id) && placed.insert(*id)).cloned().collect();
    out.extend(ids.iter().filter(|id| !placed.contains(id)).cloned());
    out
}

/// Moves the `moving` ids, as one block in `visible` order, to the gap `to_index` of `visible`.
/// `to_index` counts gaps BEFORE removal (0 before the first id, len after the last); the block
/// lands before the first non-moving id at or after it, so dropping in place changes nothing.
/// Unknown or repeated `moving` ids are ignored.
pub fn move_in_order<T: Eq + std::hash::Hash + Clone>(visible: &[T], moving: &[T], to_index: usize) -> Vec<T> {
    let moving: std::collections::HashSet<&T> = moving.iter().collect();
    let mut taken: std::collections::HashSet<&T> = std::collections::HashSet::new();
    let mut block: Vec<T> = Vec::new();
    let mut rest: Vec<T> = Vec::with_capacity(visible.len());
    // Where the block goes in `rest`: before the first id that stays at or after `to_index`.
    let mut insert_at = None;
    for (index, id) in visible.iter().enumerate() {
        if moving.contains(id) {
            if taken.insert(id) {
                block.push(id.clone());
            }
            continue;
        }
        if index >= to_index && insert_at.is_none() {
            insert_at = Some(rest.len());
        }
        rest.push(id.clone());
    }
    let at = insert_at.unwrap_or(rest.len());
    rest.splice(at..at, block);
    rest
}

/// Ties broken by name, then id. [`Sort::Custom`] sorts as [`Sort::Changed`] here.
pub fn sort_entries(entries: &mut [&Entry], sort: Sort) {
    let recency = |overview: &Overview| overview.used_at.filter(|used| *used > 0).unwrap_or(overview.updated_at);
    match sort {
        Sort::Used => entries.sort_by_cached_key(|entry| {
            (Reverse(recency(&entry.overview)), fold(&entry.overview.title), entry.id)
        }),
        Sort::Changed | Sort::Custom => entries.sort_by_cached_key(|entry| {
            (Reverse(entry.overview.updated_at), fold(&entry.overview.title), entry.id)
        }),
        Sort::Name => entries.sort_by_cached_key(|entry| {
            (fold(&entry.overview.title), fold(&entry.overview.subtitle), entry.id)
        }),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Counts {
    /// Neither trashed nor archived.
    pub all: usize,
    pub favorites: usize,
    pub authenticator: usize,
    pub archive: usize,
    pub trash: usize,
    /// By kind, neither trashed nor archived.
    pub kinds: BTreeMap<ItemKind, usize>,
    /// Locked protected-section items by kind, not trashed. Counted nowhere else.
    pub locked: BTreeMap<ItemKind, usize>,
    /// Tag tree with counts ([`organize::tag_tree`]).
    pub tags: Vec<TagNode>,
}

impl Counts {
    /// Excludes locked items; add [`Counts::locked_of`] where they should count.
    pub fn of(&self, category: &Category) -> usize {
        match category {
            Category::All => self.all,
            Category::Favorites => self.favorites,
            Category::Kind(kind) => self.kinds.get(kind).copied().unwrap_or(0),
            Category::Authenticator => self.authenticator,
            Category::Tag(tag) => {
                let tag = organize::clean_tag(tag).to_lowercase();
                self.tags.iter().find(|node| node.path.to_lowercase() == tag).map_or(0, |node| node.count as usize)
            }
            Category::Archive => self.archive,
            Category::Trash => self.trash,
        }
    }

    pub fn locked_of(&self, kind: ItemKind) -> usize {
        self.locked.get(&kind).copied().unwrap_or(0)
    }

    pub fn locked_total(&self) -> usize {
        self.locked.values().sum()
    }

    /// Non-empty everyday and technical categories, in order, for a home screen. All and Favorites
    /// are not included.
    pub fn present(&self) -> (Vec<Category>, Vec<Category>) {
        let has = |category: &Category| self.of(category) > 0;
        (everyday_order().into_iter().filter(has).collect(), technical_order().into_iter().filter(has).collect())
    }
}

pub fn counts(entries: &[Entry]) -> Counts {
    let mut counts = Counts::default();
    for entry in entries {
        let overview = &entry.overview;
        if entry.locked {
            if !overview.trashed {
                *counts.locked.entry(overview.kind).or_default() += 1;
            }
            continue;
        }
        if overview.trashed {
            counts.trash += 1;
            continue;
        }
        if overview.archived() {
            counts.archive += 1;
            continue;
        }
        counts.all += 1;
        counts.favorites += usize::from(overview.favorite);
        counts.authenticator += usize::from(is_authenticator(overview));
        *counts.kinds.entry(overview.kind).or_default() += 1;
    }
    counts.tags = organize::tag_tree(entries.iter().filter(|entry| !entry.locked).map(|entry| &entry.overview));
    counts
}

/// Includes tags without items (count 0) and icons ([`organize::vault_tag_tree`]).
pub fn vault_counts(vault: &crate::vault::UnlockedVault) -> Counts {
    let mut counts = counts(vault.entries());
    counts.tags = organize::vault_tag_tree(vault);
    counts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::{AppLink, Platform};

    fn item(kind: ItemKind, title: &str) -> Overview {
        Overview::new(kind, title)
    }

    fn entry(overview: Overview) -> Entry {
        Entry { id: ItemId::generate().unwrap(), revision: 0, overview, locked: false }
    }

    fn titles(entries: &[Entry], ids: &[ItemId]) -> Vec<String> {
        ids.iter()
            .map(|id| entries.iter().find(|entry| entry.id == *id).unwrap().overview.title.clone())
            .collect()
    }

    #[test]
    fn every_word_must_be_found_somewhere() {
        let mut github = item(ItemKind::Login, "GitHub");
        github.subtitle = "ada@example.com".into();
        github.urls.push("https://github.com/login".into());
        github.tags.push("Work/Code".into());
        let query = |text: &str| Query::parse(text).matches(&github);
        assert!(query(""));
        assert!(query("   "));
        assert!(query("github"));
        assert!(query("git work"));
        assert!(query("WORK   ada"));
        assert!(query("code github.com/login"));
        assert!(query("ada github"));
        assert!(!query("github gitlab"));
        // A word never runs from one field into the next.
        assert!(!query("githubada"));
    }

    #[test]
    fn folds_turkish_letters_and_accents() {
        let mut bank = item(ItemKind::Login, "İş Bankası");
        bank.subtitle = "ŞİFRE".into();
        assert!(Query::parse("is bankasi").matches(&bank));
        assert!(Query::parse("İŞ").matches(&bank));
        assert!(Query::parse("sifre").matches(&bank));
        assert!(Query::parse("şifre").matches(&bank));
        assert!(Query::parse("ISTANBUL").matches(&item(ItemKind::Note, "İstanbul notları")));
        assert!(Query::parse("cafe").matches(&item(ItemKind::Note, "Café")));
        assert_eq!(fold("İıIi"), "iiii");
    }

    #[test]
    fn finds_apps_and_cards() {
        let mut steam = item(ItemKind::Login, "Oyun");
        steam.apps.push(AppLink { platform: Platform::Windows, id: "steamwebhelper.exe".into(), title: String::new(), name: "Steam".into(), ..AppLink::default() });
        steam.apps.push(AppLink { platform: Platform::Android, id: "com.valvesoftware.android.steam.community".into(), title: String::new(), name: String::new(), ..AppLink::default() });
        assert!(Query::parse("steam").matches(&steam));
        assert!(Query::parse("valvesoftware").matches(&steam));

        let mut card = item(ItemKind::Card, "Maaş kartı");
        cards::stamp(&mut card.extra, &cards::Info { network: Some(Network::Amex), issuer: Some("Garanti BBVA"), ..Default::default() });
        assert!(Query::parse("garanti").matches(&card));
        assert!(Query::parse("american").matches(&card));
        assert!(Query::parse("amex").matches(&card));
        assert!(Query::parse("maas").matches(&card));
    }

    #[test]
    fn matches_other_lists() {
        let query = Query::parse("ali git");
        assert!(query.matches_fields(&["GitHub", "ali@example.com"]));
        assert!(!query.matches_fields(&["GitHub"]));
        assert!(Query::parse("").matches_fields::<&str>(&[]));
    }

    #[test]
    fn categories_take_what_they_should() {
        let mut archived = item(ItemKind::Login, "a");
        archived.set_archived(true);
        archived.favorite = true;
        let mut trashed = item(ItemKind::Login, "t");
        trashed.trashed = true;
        trashed.set_archived(true);
        let mut code = item(ItemKind::Login, "c");
        code.has_totp = true;
        let bare_authenticator = item(ItemKind::Authenticator, "x");
        let mut tagged = item(ItemKind::Note, "n");
        tagged.tags.push("Work/Servers".into());

        assert!(!Category::All.takes(&archived) && !Category::Favorites.takes(&archived));
        assert!(Category::Archive.takes(&archived) && !Category::Trash.takes(&archived));
        assert!(Category::Trash.takes(&trashed) && !Category::Archive.takes(&trashed));
        assert!(Category::Authenticator.takes(&code) && Category::Authenticator.takes(&bare_authenticator));
        assert!(!Category::Authenticator.takes(&tagged));
        assert!(Category::Tag("work".into()).takes(&tagged));
        assert!(Category::Tag("Work/Servers".into()).takes(&tagged));
        assert!(!Category::Tag("Work/Db".into()).takes(&tagged));
        assert!(Category::Kind(ItemKind::Note).takes(&tagged));
    }

    #[test]
    fn keys_round_trip() {
        let all = [
            Category::All,
            Category::Favorites,
            Category::Authenticator,
            Category::Kind(ItemKind::SshKey),
            Category::Tag("Work/Servers".into()),
            Category::Archive,
            Category::Trash,
        ];
        for category in all {
            assert_eq!(Category::from_key(&category.key()), Some(category));
        }
        assert_eq!(Category::from_key("favorites"), Some(Category::Favorites));
        assert_eq!(Category::from_key("codes"), Some(Category::Authenticator));
        assert_eq!(Category::from_key("login"), Some(Category::Kind(ItemKind::Login)));
        assert_eq!(Category::from_key(""), Some(Category::All));
        assert_eq!(Category::from_key("tag: Work / "), Some(Category::Tag("Work".into())));
        assert_eq!(Category::from_key("kind:nope"), None);
        assert_eq!(Category::from_key("tag:"), None);
        assert_eq!(Sort::from_key("recent"), Some(Sort::Used));
        assert!(Sort::IN_TAG.iter().all(|sort| Sort::from_key(sort.key()) == Some(*sort)));
        assert_eq!(Sort::from_key(" custom "), Some(Sort::Custom));
        assert!(!Sort::ALL.contains(&Sort::Custom), "only inside a tag or Favorites");
        for category in [Category::All, Category::Authenticator, Category::Kind(ItemKind::Login), Category::Archive, Category::Trash] {
            assert!(!category.orderable() && category.sorts() == Sort::ALL, "{category:?}");
        }
        for category in [Category::Favorites, Category::Tag("Work".into())] {
            assert!(category.orderable() && category.sorts() == Sort::IN_TAG, "{category:?}");
        }
        assert!(CardFilter::ALL.iter().all(|filter| CardFilter::from_key(filter.key()) == Some(*filter)));
    }

    #[test]
    fn sorts_with_stable_ties() {
        let mut b = item(ItemKind::Login, "b");
        b.updated_at = 5;
        b.used_at = Some(50);
        let mut a = item(ItemKind::Login, "A");
        a.updated_at = 30;
        let mut c = item(ItemKind::Login, "c");
        c.updated_at = 30;
        let mut z = item(ItemKind::Login, "Z");
        z.updated_at = 50;
        let entries = vec![entry(z), entry(c), entry(b), entry(a)];
        let shown = |sort| titles(&entries, &list(&entries, &Category::All, &Query::default(), sort, CardFilter::All));
        assert_eq!(shown(Sort::Used), ["b", "Z", "A", "c"]);
        assert_eq!(shown(Sort::Changed), ["Z", "A", "c", "b"]);
        assert_eq!(shown(Sort::Name), ["A", "b", "c", "Z"]);
    }

    #[test]
    fn custom_order_puts_the_placed_first_then_the_rest_as_listed() {
        // The list as `list` gives it for Sort::Custom: last changed first.
        let listed = vec!["new", "e", "d", "c", "b", "a"];
        // Saved earlier: "gone" left the tag, a repeat, "new" never placed.
        let order = ["c", "gone", "a", "e", "c", "b", "d"];
        assert_eq!(custom_order(listed.clone(), &order), ["c", "a", "e", "b", "d", "new"]);
        // Nothing saved: as listed. A search narrows both.
        assert_eq!(custom_order(listed.clone(), &[]), listed);
        assert_eq!(custom_order(vec!["new", "b", "a"], &order), ["a", "b", "new"]);

        // Without an order, Custom lists as Changed.
        let mut old = item(ItemKind::Login, "old");
        old.updated_at = 1;
        let mut newer = item(ItemKind::Login, "newer");
        newer.updated_at = 2;
        let entries = vec![entry(old), entry(newer)];
        let ids = |sort| list(&entries, &Category::All, &Query::default(), sort, CardFilter::All);
        assert_eq!(ids(Sort::Custom), ids(Sort::Changed));
        assert_eq!(titles(&entries, &ids(Sort::Custom)), ["newer", "old"]);
    }

    #[test]
    fn moving_items_in_a_custom_order() {
        let list = ["a", "b", "c", "d", "e"];
        let moved = |moving: &[&'static str], to: usize| move_in_order(&list, moving, to);
        // One item down: the gap before "e" (index 4), counted before taking it out.
        assert_eq!(moved(&["b"], 4), ["a", "c", "d", "b", "e"]);
        // Up, to the start, to the end (and past it).
        assert_eq!(moved(&["d"], 1), ["a", "d", "b", "c", "e"]);
        assert_eq!(moved(&["d"], 0), ["d", "a", "b", "c", "e"]);
        assert_eq!(moved(&["b"], 5), ["a", "c", "d", "e", "b"]);
        assert_eq!(moved(&["b"], 99), ["a", "c", "d", "e", "b"]);
        // Onto its own place, or the gap right after it: nothing changes.
        assert_eq!(moved(&["c"], 2), list);
        assert_eq!(moved(&["c"], 3), list);
        // A block stays together, in list order, wherever its members were.
        assert_eq!(moved(&["e", "b"], 0), ["b", "e", "a", "c", "d"]);
        assert_eq!(moved(&["a", "c"], 4), ["b", "d", "a", "c", "e"]);
        assert_eq!(moved(&["a", "c"], 5), ["b", "d", "e", "a", "c"]);
        // Dropped onto one of its own members: before the next one that stays.
        assert_eq!(moved(&["b", "d"], 3), ["a", "c", "b", "d", "e"]);
        assert_eq!(moved(&["a", "b"], 1), list);
        // Ids not in the list, and repeats, are ignored; nothing to move: as it is.
        assert_eq!(moved(&["x", "d", "d"], 0), ["d", "a", "b", "c", "e"]);
        assert_eq!(moved(&["x"], 0), list);
        assert_eq!(moved(&[], 2), list);
        assert!(move_in_order::<&str>(&[], &["a"], 0).is_empty());
    }

    #[test]
    fn lists_categories_searches_and_cards() {
        let mut credit = item(ItemKind::Card, "Bonus");
        cards::stamp(&mut credit.extra, &cards::Info { kind: Some(Kind::Credit), ..Default::default() });
        let mut debit = item(ItemKind::Card, "Maaş");
        cards::stamp(&mut debit.extra, &cards::Info { kind: Some(Kind::Debit), virtual_only: true, ..Default::default() });
        let unknown = item(ItemKind::Card, "Eski");
        let mut locked = entry(item(ItemKind::Server, "gizli"));
        locked.locked = true;
        let entries = vec![entry(credit), entry(debit), entry(unknown), entry(item(ItemKind::Login, "Bonus site")), locked];
        let cards_of = |filter| {
            titles(&entries, &list(&entries, &Category::Kind(ItemKind::Card), &Query::default(), Sort::Name, filter))
        };
        assert_eq!(cards_of(CardFilter::All), ["Bonus", "Eski", "Maaş"]);
        assert_eq!(cards_of(CardFilter::Credit), ["Bonus"]);
        assert_eq!(cards_of(CardFilter::Debit), ["Maaş"]);
        assert_eq!(cards_of(CardFilter::Virtual), ["Maaş"]);
        // The card filter narrows cards only.
        let all = list(&entries, &Category::All, &Query::parse("bonus"), Sort::Name, CardFilter::Debit);
        assert_eq!(titles(&entries, &all), ["Bonus", "Bonus site"]);
        // Locked items are never listed.
        assert!(list(&entries, &Category::Kind(ItemKind::Server), &Query::default(), Sort::Name, CardFilter::All).is_empty());
    }

    #[test]
    fn counts_each_category() {
        let mut fav = item(ItemKind::Login, "f");
        fav.favorite = true;
        fav.has_totp = true;
        fav.tags.push("Work/Servers".into());
        let mut archived = item(ItemKind::Login, "a");
        archived.set_archived(true);
        let mut trashed = item(ItemKind::Note, "t");
        trashed.trashed = true;
        let mut locked = entry(item(ItemKind::SshKey, ""));
        locked.locked = true;
        let entries = vec![entry(fav), entry(archived), entry(trashed), entry(item(ItemKind::Authenticator, "x")), locked];
        let counts = counts(&entries);
        assert_eq!((counts.all, counts.favorites, counts.authenticator, counts.archive, counts.trash), (2, 1, 2, 1, 1));
        assert_eq!(counts.of(&Category::Kind(ItemKind::Login)), 1);
        assert_eq!(counts.of(&Category::Kind(ItemKind::Note)), 0);
        assert_eq!(counts.of(&Category::Tag("work".into())), 1);
        assert_eq!(counts.of(&Category::Kind(ItemKind::SshKey)), 0);
        assert_eq!((counts.locked_of(ItemKind::SshKey), counts.locked_total()), (1, 1));
        let (everyday, technical) = counts.present();
        assert_eq!(everyday, [Category::Kind(ItemKind::Login), Category::Authenticator]);
        assert!(technical.is_empty());
        // Each category counts what it lists.
        for category in everyday_order().into_iter().chain([Category::All, Category::Favorites, Category::Archive, Category::Trash]) {
            let listed = list(&entries, &category, &Query::default(), Sort::Used, CardFilter::All).len();
            assert_eq!(counts.of(&category), listed, "{category:?}");
        }
    }

    #[test]
    #[ignore = "timing; run by hand: cargo test -p keycove-core --release -- --ignored listing"]
    fn searches_thousands_quickly() {
        let entries: Vec<Entry> = (0..5000)
            .map(|index| {
                let mut overview = item(ItemKind::Login, &format!("Site {index} İş"));
                overview.subtitle = format!("user{index}@example.com");
                overview.urls.push(format!("https://login.site{index}.example.com/path"));
                overview.tags.push("Work/Servers".into());
                entry(overview)
            })
            .collect();
        let started = std::time::Instant::now();
        for text in ["s", "si", "sit", "site 4", "site 49", "site 499 is"] {
            list(&entries, &Category::All, &Query::parse(text), Sort::Name, CardFilter::All);
        }
        eprintln!("6 searches over 5000 items: {:?}", started.elapsed());
    }

    #[test]
    fn initials_are_the_first_letter_or_digit() {
        assert_eq!(initial("github").as_deref(), Some("G"));
        assert_eq!(initial("  @home").as_deref(), Some("H"));
        assert_eq!(initial("ıslak").as_deref(), Some("I"));
        assert_eq!(initial("şirket").as_deref(), Some("Ş"));
        assert_eq!(initial("ßeta").as_deref(), Some("S"));
        assert_eq!(initial("7zip").as_deref(), Some("7"));
        assert_eq!(initial("— !"), None);
        assert_eq!(initial(""), None);
    }

    #[test]
    fn cards_group_by_bank_in_any_case() {
        let cards = [("a", Some(" Garanti ")), ("b", None), ("c", Some("garanti")), ("d", Some("Akbank")), ("e", Some("  "))];
        let groups = group_by_issuer(cards, |(_, issuer)| issuer.map(str::to_owned));
        let shown: Vec<(String, Vec<&str>)> =
            groups.into_iter().map(|(name, members)| (name, members.into_iter().map(|(id, _)| id).collect())).collect();
        assert_eq!(
            shown,
            [("Akbank".to_owned(), vec!["d"]), ("Garanti".to_owned(), vec!["a", "c"]), (String::new(), vec!["b", "e"])]
        );
    }
}
