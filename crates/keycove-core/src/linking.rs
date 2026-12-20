//! Linking a standalone authenticator to the login it belongs to: the code moves into the login,
//! so the login shows its 2FA code next to the password and the browser extension can fill it.

use crate::model::{ItemKind, Overview};
use crate::{ItemId, UnlockedVault};
use keycove_i18n::t;

/// A candidate scoring this much or more is offered as a match.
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

/// How sure we are that `authenticator` is the second factor of `login`: 2 or more when the
/// service names match (a suggestion), 1 for the same account name alone (people reuse those).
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

/// What `id` can be linked with, best matches first: logins without a code for a standalone
/// authenticator, standalone authenticators for a login without one. With the match score.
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

/// Moves `authenticator`'s code into `login` and puts the authenticator in the trash. Gives the
/// login's title, or the reason it couldn't, in words for the person.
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
    fn ignores_common_words() {
        let otp = item(ItemKind::Authenticator, "Google Account", "", &[]);
        let other = item(ItemKind::Login, "Microsoft account", "", &["https://login.live.com"]);
        assert_eq!(affinity(&otp, &other), 0);
    }
}
