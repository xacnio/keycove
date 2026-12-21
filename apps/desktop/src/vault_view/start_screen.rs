// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Where the vault opens after unlock: a chosen list or the last place, both device-local.
//! Keys: `all`, `fav`, `kind:<id>` (`kind:otp` is Authenticator), `archive`, `trash`,
//! `generator`, `audit`, `emails`, `tag:<path>`, and `last` for the setting.

use super::select::Choice;
use super::settings_page::section;
use super::{Category, NavGroup, VaultView, nav_entries};
use crate::{store, tag_icons};
use gpui::prelude::*;
use gpui::{AnyElement, Context, SharedString, div};
use keycove_core::organize;
use keycove_i18n::t;

pub(super) const LAST: &str = "last";
pub(super) const ALL: &str = "all";
const TAG: &str = "tag:";
const KIND: &str = "kind:";

/// Select key and width (room for a tag path).
const SELECT: &str = "start-screen";
const WIDTH: f32 = 220.;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Place {
    pub(super) category: Category,
    pub(super) tag: Option<String>,
}

impl Place {
    fn all() -> Self {
        Self { category: Category::All, tag: None }
    }
}

/// `None` for settings (never a start screen) and for a tag list without its tag.
pub(super) fn key_of(category: Category, tag: Option<&str>) -> Option<String> {
    Some(match category {
        Category::All => ALL.to_owned(),
        Category::Favorites => "fav".to_owned(),
        Category::Kind(kind) => format!("{KIND}{}", crate::item_kinds::id(kind)),
        Category::Authenticator => format!("{KIND}otp"),
        Category::Tag => {
            let path = organize::clean_tag(tag?);
            if path.is_empty() {
                return None;
            }
            format!("{TAG}{path}")
        }
        Category::Archive => "archive".to_owned(),
        Category::Trash => "trash".to_owned(),
        Category::Generator => "generator".to_owned(),
        Category::Audit => "audit".to_owned(),
        Category::Emails => "emails".to_owned(),
        Category::Settings => return None,
    })
}

fn categories() -> Vec<Category> {
    let mut list = vec![Category::All];
    list.extend(nav_entries().into_iter().map(|entry| entry.category));
    list.extend([Category::Archive, Category::Trash]);
    list
}

/// `None` for unknown keys and for `last`, which names no list by itself.
pub(super) fn parse(key: &str) -> Option<Place> {
    if let Some(path) = key.strip_prefix(TAG) {
        let path = organize::clean_tag(path);
        return (!path.is_empty()).then_some(Place { category: Category::Tag, tag: Some(path) });
    }
    categories()
        .into_iter()
        .find(|&category| key_of(category, None).as_deref() == Some(key))
        .map(|category| Place { category, tag: None })
}

/// All, archive and trash are never hidden.
fn hidden(category: Category, hidden_nav: &[String]) -> bool {
    nav_entries().iter().any(|entry| entry.category == category && entry.hidden(hidden_nav))
}

/// Hidden categories, missing tags and unknown keys open All. `tags` gives the vault's spelling.
pub(super) fn resolve<S: AsRef<str>>(start: &str, last: &str, hidden_nav: &[String], tags: &[S]) -> Place {
    let key = if start == LAST { last } else { start };
    let Some(mut place) = parse(key) else {
        return Place::all();
    };
    if let Some(path) = &place.tag {
        let wanted = organize::tag_key(path);
        match tags.iter().find(|tag| organize::tag_key(tag.as_ref()) == wanted) {
            Some(tag) => place.tag = Some(tag.as_ref().to_owned()),
            None => return Place::all(),
        }
    }
    if hidden(place.category, hidden_nav) {
        return Place::all();
    }
    place
}

/// Key after tag `from` was renamed to `to` (`to` empty: deleted); All once the tag is gone.
pub(super) fn moved(key: &str, from: &str, to: &str) -> String {
    match key.strip_prefix(TAG) {
        Some(path) => organize::moved_path(path, from, to).map_or_else(|| ALL.to_owned(), |path| format!("{TAG}{path}")),
        None => key.to_owned(),
    }
}

/// Tags compare case-insensitively; an empty key means All.
fn same(a: &str, b: &str) -> bool {
    let normal = |key: &str| match key.strip_prefix(TAG) {
        Some(path) => format!("{TAG}{}", organize::tag_key(path)),
        None if key.is_empty() => ALL.to_owned(),
        None => key.to_owned(),
    };
    normal(a) == normal(b)
}

impl VaultView {
    pub(super) fn open_start(&mut self, cx: &mut Context<Self>) {
        let place = resolve(&self.settings.start_screen, &self.settings.last_place, &self.settings.hidden_nav, &self.tag_paths());
        match place.tag {
            Some(tag) => self.open_tag(tag, cx),
            None => self.set_category(place.category, cx),
        }
    }

    /// Records the open list as the last place, writing only on change. Settings don't count.
    pub(super) fn note_place(&mut self) {
        let Some(key) = key_of(self.category, self.organize.tag.as_deref()) else {
            return;
        };
        if key == self.settings.last_place || (key == ALL && self.settings.last_place.is_empty()) {
            return;
        }
        self.settings.last_place = key;
        let _ = store::save_start_screen(&self.settings);
    }

    /// Follows a tag rename (`to` empty: deleted), as folded tags do.
    pub(super) fn follow_tag_start(&mut self, from: &str, to: &str) {
        let start = moved(&self.settings.start_screen, from, to);
        let last = moved(&self.settings.last_place, from, to);
        if start != self.settings.start_screen || last != self.settings.last_place {
            self.settings.start_screen = start;
            self.settings.last_place = last;
            let _ = store::save_start_screen(&self.settings);
        }
    }

    pub(super) fn render_start_screen(&self, cx: &mut Context<Self>) -> AnyElement {
        let hidden_nav = &self.settings.hidden_nav;
        let mut keys: Vec<String> = Vec::new();
        let mut choices: Vec<Choice<usize>> = Vec::new();
        let mut add = |key: String, label: SharedString, glyph: &'static str, tint: Option<u32>, divider: bool| {
            choices.push(Choice::new(keys.len(), label).glyph(glyph).tint(tint).divider(divider));
            keys.push(key);
        };
        add(LAST.to_owned(), t("Last place").into(), "History", None, false);
        add(ALL.to_owned(), t("All").into(), "Grid", None, false);
        let entries = nav_entries();
        let shown = |group: NavGroup| entries.iter().filter(move |entry| entry.group == group && !entry.hidden(hidden_nav));
        for entry in shown(NavGroup::Top) {
            add(key_of(entry.category, None).unwrap_or_default(), entry.label.into(), entry.glyph, None, false);
        }
        for (index, entry) in shown(NavGroup::Categories).chain(shown(NavGroup::Technical)).enumerate() {
            add(key_of(entry.category, None).unwrap_or_default(), entry.label.into(), entry.glyph, None, index == 0);
        }
        add(key_of(Category::Archive, None).unwrap_or_default(), t("Archive").into(), "Archive", None, true);
        add(key_of(Category::Trash, None).unwrap_or_default(), t("Trash").into(), "Trash", None, false);
        for entry in shown(NavGroup::Tools) {
            add(key_of(entry.category, None).unwrap_or_default(), entry.label.into(), entry.glyph, None, false);
        }
        for (index, node) in self.tag_nodes().into_iter().enumerate() {
            let label = node.path.split('/').collect::<Vec<_>>().join(" / ");
            let look = tag_icons::Look::of(node.icon.as_deref(), node.color.as_deref());
            add(format!("{TAG}{}", node.path), label.into(), look.glyph, look.own(), index == 0);
        }
        // A start no longer offered (tag gone, category hidden) shows as what opens: All.
        let current = keys
            .iter()
            .position(|key| same(key, &self.settings.start_screen))
            .or_else(|| keys.iter().position(|key| key == ALL))
            .unwrap_or_default();
        let select = self.select_with(
            SELECT,
            choices,
            current,
            WIDTH,
            move |this, index, _, cx| {
                // All is the default, stored as empty.
                let key = keys.get(index).filter(|key| *key != ALL).cloned().unwrap_or_default();
                this.set_setting(cx, |settings| settings.start_screen = key);
            },
            cx,
        );
        section("Home", t("Start screen"), t("Which list Keycove opens on. Kept on this device."), div().flex().child(select).into_any_element())
    }

    #[cfg(debug_assertions)]
    pub(super) fn demo_start_screen(&mut self, cx: &mut Context<Self>) {
        if let Some(vault) = self.vault.as_mut() {
            for tag in ["Bank", "Bank/Cards", "Family", "Home/Router", "School", "Shopping", "Travel", "Work/Clients"] {
                let _ = vault.create_tag(tag);
            }
        }
        self.settings.start_screen = format!("{TAG}Work/Dev");
        self.set_category(Category::Settings, cx);
        self.settings_page.section = super::settings_page::Section::General;
        self.settings_page.open_select(SELECT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keycove_core::model::ItemKind;

    fn place(category: Category, tag: Option<&str>) -> Place {
        Place { category, tag: tag.map(str::to_owned) }
    }

    #[test]
    fn keys_name_their_lists_and_back() {
        for category in categories() {
            let key = key_of(category, None).expect("every category but the settings has a key");
            assert_eq!(parse(&key), Some(place(category, None)), "{key}");
        }
        assert_eq!(key_of(Category::Kind(ItemKind::Login), None).as_deref(), Some("kind:login"));
        assert_eq!(key_of(Category::Authenticator, None).as_deref(), Some("kind:otp"));
        assert_eq!(key_of(Category::Kind(ItemKind::SshKey), None).as_deref(), Some("kind:ssh_key"));
        assert_eq!(key_of(Category::Favorites, None).as_deref(), Some("fav"));
        assert_eq!(parse("kind:otp"), Some(place(Category::Authenticator, None)));
        assert_eq!(key_of(Category::Tag, Some(" Work / Dev ")).as_deref(), Some("tag:Work/Dev"));
        assert_eq!(parse("tag:Work/Dev"), Some(place(Category::Tag, Some("Work/Dev"))));
        assert_eq!(key_of(Category::Settings, None), None);
        assert_eq!(key_of(Category::Tag, None), None);
        assert_eq!(key_of(Category::Tag, Some(" / ")), None);
        for unknown in ["", "last", "settings", "kind:", "kind:spaceship", "tag:", "tag: / ", "Fav"] {
            assert_eq!(parse(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn opens_the_start_or_all() {
        let none: [&str; 0] = [];
        let tags = ["Work", "Work/Dev", "Personal"];
        let shown = Vec::new();
        assert_eq!(resolve("", "fav", &shown, &tags), Place::all());
        assert_eq!(resolve("spaceship", "", &shown, &tags), Place::all());
        assert_eq!(resolve("fav", "trash", &shown, &tags), place(Category::Favorites, None));
        assert_eq!(resolve("kind:card", "", &shown, &none), place(Category::Kind(ItemKind::Card), None));
        assert_eq!(resolve("archive", "", &shown, &none), place(Category::Archive, None));
        assert_eq!(resolve(LAST, "audit", &shown, &tags), place(Category::Audit, None));
        assert_eq!(resolve(LAST, "", &shown, &tags), Place::all());
        assert_eq!(resolve(LAST, LAST, &shown, &tags), Place::all());
        assert_eq!(resolve("tag:work/dev", "", &shown, &tags), place(Category::Tag, Some("Work/Dev")));
        assert_eq!(resolve(LAST, "tag:Personal", &shown, &tags), place(Category::Tag, Some("Personal")));
        assert_eq!(resolve("tag:Old", "", &shown, &tags), Place::all());
        assert_eq!(resolve(LAST, "tag:Work/Dev", &shown, &none), Place::all());
        // The archive and trash are never hidden.
        let hidden = vec!["card".to_owned(), "ssh_key".to_owned(), "fav".to_owned(), "otp".to_owned(), "archive".to_owned()];
        assert_eq!(resolve("kind:card", "", &hidden, &tags), Place::all());
        assert_eq!(resolve("kind:ssh_key", "", &hidden, &tags), Place::all());
        assert_eq!(resolve("fav", "", &hidden, &tags), Place::all());
        assert_eq!(resolve("kind:otp", "", &hidden, &tags), Place::all());
        assert_eq!(resolve("archive", "", &hidden, &tags), place(Category::Archive, None));
        assert_eq!(resolve("kind:login", "", &hidden, &tags), place(Category::Kind(ItemKind::Login), None));
    }

    #[test]
    fn tag_keys_follow_a_rename() {
        assert_eq!(moved("tag:Work/Dev", "Work", "Job"), "tag:Job/Dev");
        assert_eq!(moved("tag:work", "Work", "Job/Office"), "tag:Job/Office");
        assert_eq!(moved("tag:Workshop", "Work", "Job"), "tag:Workshop");
        assert_eq!(moved("tag:Work/Dev", "Work", ""), ALL);
        assert_eq!(moved("tag:Personal", "Work", ""), "tag:Personal");
        for key in ["", LAST, "fav", "kind:login"] {
            assert_eq!(moved(key, "Work", ""), key);
        }
    }

    #[test]
    fn keys_compare_as_lists() {
        assert!(same("tag:Work/Dev", "tag:work/dev"));
        assert!(same("", ALL));
        assert!(!same("", LAST));
        assert!(!same("tag:Work", "tag:Work/Dev"));
        assert!(!same("fav", "tag:fav"));
    }
}
