// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Links a standalone authenticator to its login: the code moves into the login.

use crate::model::{ItemKind, Overview};
use crate::{ItemId, UnlockedVault};
use keycove_i18n::t;

/// Minimum score to offer a candidate.
pub const SUGGESTED: u32 = 2;

/// Words too common in titles and addresses to say two items belong together.
const NOISE: &[&str] = &[
    "www", "com", "net", "org", "http", "https", "login", "account", "accounts", "hesap", "giris", "app", "mail", "the",
];

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|word| word.chars().count() >= 3 && !NOISE.contains(&word.as_str()))
}

/// 2+ when service names match (a suggestion), 1 for the same account name alone.
pub fn affinity(authenticator: &Overview, login: &Overview) -> u32 {
    let mut score = 0;
    let account = authenticator.subtitle.trim();
    if !account.is_empty() && account.eq_ignore_ascii_case(login.subtitle.trim()) {
        score += 1;
    }
    let login_words: Vec<String> = words(&login.title)
        .chain(login.urls.iter().flat_map(|url| words(url).collect::<Vec<_>>()))
        .collect();
    if words(&authenticator.title).any(|word| login_words.contains(&word)) {
        score += SUGGESTED;
    }
    score
}

/// Best first: code-less logins for an authenticator, or standalone authenticators for a login.
pub fn candidates(vault: &UnlockedVault, id: ItemId) -> Vec<(ItemId, u32)> {
    let Some(this) = vault.entry(id).map(|entry| &entry.overview) else {
        return Vec::new();
    };
    let wanted = match this.kind {
        ItemKind::Authenticator => ItemKind::Login,
        ItemKind::Login if !this.has_totp => ItemKind::Authenticator,
        _ => return Vec::new(),
    };
    let mut candidates: Vec<_> = vault
        .entries()
        .iter()
        .filter(|entry| entry.id != id && !entry.overview.trashed && entry.overview.kind == wanted)
        .filter(|entry| wanted == ItemKind::Authenticator || !entry.overview.has_totp)
        .map(|entry| {
            let score = match wanted {
                ItemKind::Login => affinity(this, &entry.overview),
                _ => affinity(&entry.overview, this),
            };
            (entry.id, score, entry.overview.title.to_lowercase())
        })
        .collect();
    candidates.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.2.cmp(&b.2)));
    candidates.into_iter().map(|(id, score, _)| (id, score)).collect()
}

/// Moves the code into `login` and trashes the authenticator. Returns the login's title, or a
/// user-facing error.
pub fn link(vault: &mut UnlockedVault, login: ItemId, authenticator: ItemId) -> Result<String, String> {
    let totp = vault
        .details(authenticator)
        .map_err(|error| error.to_string())?
        .totp
        .take()
        .ok_or(t("This Authenticator has no code"))?;
    let mut details = vault.details(login).map_err(|error| error.to_string())?;
    if details.totp.is_some() {
        return Err(t("This login already has an Authenticator").into());
    }
    details.totp = Some(totp);
    let mut overview = vault.entry(login).ok_or(t("Login not found"))?.overview.clone();
    overview.has_totp = true;
    let title = overview.title.clone();
    vault.update(login, overview, Some(&details)).map_err(|error| error.to_string())?;
    vault
        .edit_overview(authenticator, |overview| overview.trashed = true)
        .map_err(|error| error.to_string())?;
    Ok(title)
}

/// A code without an address, used on a page it matched only by name (`GitHub` on github.com), gets
/// that page's origin. From then on it fits by address alone, so a look-alike site (`github.evil`)
/// no longer gets it. True when an address was added.
pub fn bind_named_code(vault: &mut UnlockedVault, id: ItemId, pages: &[&str]) -> crate::Result<bool> {
    use crate::matching::{Target, fit_by_name, page_of};
    let Some(entry) = vault.entry(id) else {
        return Ok(false);
    };
    if !entry.overview.urls.is_empty() {
        return Ok(false);
    }
    let page = pages
        .iter()
        .map(|page| page_of(page))
        .find(|page| !page.is_empty() && fit_by_name(&entry.overview, &Target::page(page)).is_some());
    let Some(page) = page else {
        return Ok(false);
    };
    let address = crate::model::page_address(&page);
    let origin = match address.split_once("://") {
        Some((scheme, rest)) => format!("{scheme}://{}", rest.split('/').next().unwrap_or_default()),
        None => return Ok(false),
    };
    vault.edit_overview(id, |overview| overview.urls.push(origin))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: ItemKind, title: &str, subtitle: &str, urls: &[&str]) -> Overview {
        let mut overview = Overview::new(kind, title);
        overview.subtitle = subtitle.into();
        overview.urls = urls.iter().map(|url| (*url).to_owned()).collect();
        overview
    }

    #[test]
    fn matches_by_service_and_account() {
        let otp = item(ItemKind::Authenticator, "GitHub", "alperen@example.com", &[]);
        let github = item(ItemKind::Login, "Work", "alperen@example.com", &["https://github.com/login"]);
        let gitlab = item(ItemKind::Login, "GitLab", "someone", &["https://gitlab.com"]);
        let same_user = item(ItemKind::Login, "Forum", "alperen@example.com", &["https://forum.example.org"]);
        assert_eq!(affinity(&otp, &github), 3);
        assert_eq!(affinity(&otp, &gitlab), 0);
        assert_eq!(affinity(&otp, &same_user), 1);
    }

    #[test]
    fn a_code_used_by_name_is_bound_to_that_site() {
        use crate::matching::{Options, Target, Want, rank};
        let dir = tempfile::tempdir().unwrap();
        let password = keycove_crypto::SecretBytes::from_slice(b"linking test");
        let (mut vault, _) =
            crate::vault::Vault::create_with(&dir.path().join("v.keycove"), &password, keycove_crypto::KdfParams::MINIMUM).unwrap();
        let mut github = Overview::new(ItemKind::Authenticator, "GitHub");
        github.has_totp = true;
        let id = vault.add(github, &crate::model::Details::default()).unwrap();
        let codes = Options { want: Want::Codes, ..Options::default() };
        assert_eq!(rank(vault.entries(), &Target::page("https://github.evil"), codes).len(), 1);

        assert!(!bind_named_code(&mut vault, id, &["https://example.com"]).unwrap());
        assert!(bind_named_code(&mut vault, id, &["https://github.com/login?x=1"]).unwrap());
        assert_eq!(vault.entry(id).unwrap().overview.urls, ["https://github.com"]);
        assert!(rank(vault.entries(), &Target::page("https://github.evil"), codes).is_empty());
        assert_eq!(rank(vault.entries(), &Target::page("https://github.com/sessions/two-factor"), codes).len(), 1);
        // Bound once: later uses change nothing.
        assert!(!bind_named_code(&mut vault, id, &["https://github.com"]).unwrap());
    }

    #[test]
    fn ignores_common_words() {
        let otp = item(ItemKind::Authenticator, "Google Account", "", &[]);
        let other = item(ItemKind::Login, "Microsoft account", "", &["https://login.live.com"]);
        assert_eq!(affinity(&otp, &other), 0);
    }
}
