//! Answers browser requests that need the open vault.

use super::VaultView;
use gpui::Context;
use keycove_bridge::{ErrorCode, LoginSummary, Request, Response, SaveState};
use keycove_core::model::{
    Details, ItemKind, Overview, PastPassword, UrlMatch, host_of, registrable_domain, same_site, site_name,
};
use keycove_core::{ItemId, SecretString};

fn parse_id(hex: &str) -> Option<ItemId> {
    if hex.len() != 32 {
        return None;
    }
    let mut bytes = [0u8; 16];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(index * 2..index * 2 + 2)?, 16).ok()?;
    }
    Some(ItemId::from_bytes(bytes))
}

impl VaultView {
    pub fn answer_browser(&mut self, request: Request, cx: &mut Context<Self>) -> Response {
        let Some(vault) = self.vault.as_ref() else {
            return Response::error(ErrorCode::Locked, "Keycove kilitli");
        };
        match request {
            Request::List { url, wide } => {
                let mut items: Vec<_> = vault
                    .entries()
                    .iter()
                    .filter(|entry| entry.overview.kind == ItemKind::Login && !entry.overview.trashed)
                    .filter_map(|entry| {
                        let place = placement(&entry.overview, &url)?;
                        (place == Place::Here || wide).then_some((entry, place == Place::Nearby))
                    })
                    .collect();
                items.sort_by_key(|(entry, nearby)| {
                    (
                        *nearby,
                        !entry.overview.favorite,
                        std::cmp::Reverse(entry.overview.used_at.unwrap_or(0)),
                    )
                });
                Response::Logins {
                    items: items
                        .into_iter()
                        .map(|(entry, nearby)| LoginSummary {
                            id: entry.id.to_string(),
                            title: entry.overview.title.clone(),
                            username: entry.overview.subtitle.clone(),
                            has_totp: entry.overview.has_totp,
                            favorite: entry.overview.favorite,
                            nearby,
                            host: entry.overview.urls.first().map(|saved| host_of(saved)).unwrap_or_default(),
                        })
                        .collect(),
                }
            }
            Request::Fill { url, item, wide } => {
                let id = match self.checked_item(&url, &item, wide) {
                    Ok(id) => id,
                    Err(response) => return response,
                };
                let Some(vault) = self.vault.as_mut() else {
                    return Response::error(ErrorCode::Locked, "Keycove kilitli");
                };
                let details = match vault.details(id) {
                    Ok(details) => details,
                    Err(error) => return Response::error(ErrorCode::Failed, error.to_string()),
                };
                let totp = details
                    .totp
                    .as_ref()
                    .and_then(|totp| totp.code_now().ok())
                    .map(|code| SecretString::new(&code));
                let _ = vault.edit_overview(id, |overview| overview.used_at = Some(keycove_core::now_ms()));
                let title = vault.entry(id).map(|entry| entry.overview.title.clone()).unwrap_or_default();
                self.notify_toast(format!("{title} tarayıcıda dolduruldu"), cx);
                Response::Credentials {
                    username: details.username.as_ref().map(SecretString::try_clone),
                    password: details.password.as_ref().map(SecretString::try_clone),
                    totp,
                }
            }
            Request::Totp { url, item, wide } => {
                let id = match self.checked_item(&url, &item, wide) {
                    Ok(id) => id,
                    Err(response) => return response,
                };
                let Some(vault) = self.vault.as_ref() else {
                    return Response::error(ErrorCode::Locked, "Keycove kilitli");
                };
                let details = match vault.details(id) {
                    Ok(details) => details,
                    Err(error) => return Response::error(ErrorCode::Failed, error.to_string()),
                };
                match details.totp.as_ref() {
                    Some(totp) => match totp.code_now() {
                        Ok(code) => Response::Code {
                            code: SecretString::new(&code),
                            remaining: totp.remaining_at(keycove_core::totp::unix_seconds()),
                        },
                        Err(error) => Response::error(ErrorCode::Failed, error.to_string()),
                    },
                    None => Response::error(ErrorCode::NotFound, "Bu öğede doğrulayıcı yok"),
                }
            }
            Request::Check { url, username, password } => {
                let state = match self.find_login(&url, &username) {
                    // "Never on this site" stops new logins; a saved one still gets its new password.
                    None if self.never_saves(&url) => SaveState::Ignored,
                    None => SaveState::New,
                    Some((_, details)) => {
                        if details.password.as_ref().map(SecretString::expose) == Some(password.expose()) {
                            SaveState::Same
                        } else {
                            SaveState::Changed
                        }
                    }
                };
                Response::Checked { state }
            }
            Request::Save {
                url,
                title,
                username,
                password,
            } => self.save_from_browser(&url, &title, username, password, cx),
            Request::NeverSave { url } => {
                if !is_web(&url) {
                    return Response::error(ErrorCode::BadRequest, "geçersiz adres");
                }
                let domain = registrable_domain(&url);
                if !self.never_saves(&url) {
                    self.set_never_save(&domain, true, cx);
                }
                self.notify_toast(format!("{domain} için kaydetme artık sorulmayacak"), cx);
                Response::Ok
            }
            Request::Generate { rules } => {
                use keycove_core::generator::{DEFAULT_SYMBOLS, PasswordRules, symbol_mask};
                let rules = rules.map_or_else(PasswordRules::default, |rules| PasswordRules {
                    length: rules.length.clamp(PasswordRules::MIN_LENGTH, PasswordRules::MAX_LENGTH),
                    lowercase: rules.lowercase,
                    uppercase: rules.uppercase,
                    digits: rules.digits,
                    symbols: rules.symbols,
                    symbol_mask: rules.symbol_set.as_deref().map_or(DEFAULT_SYMBOLS, symbol_mask),
                    avoid_ambiguous: rules.avoid_ambiguous,
                });
                match keycove_core::generator::generate(&rules) {
                    Ok(password) => Response::Generated {
                        password,
                        bits: rules.entropy_bits().round() as u32,
                    },
                    Err(error) => Response::error(ErrorCode::BadRequest, error.to_string()),
                }
            }
            Request::Copy { text } => {
                if text.is_empty() || text.len() > 4096 {
                    return Response::error(ErrorCode::BadRequest, "kopyalanacak metin yok");
                }
                self.copy_from_browser(text.expose(), cx);
                Response::Ok
            }
            _ => Response::error(ErrorCode::BadRequest, "beklenmeyen istek"),
        }
    }

    /// The item, if it exists and belongs on the page; with `wide`, anywhere on the page's site.
    fn checked_item(&self, url: &str, item: &str, wide: bool) -> Result<ItemId, Response> {
        let id = parse_id(item).ok_or_else(|| Response::error(ErrorCode::BadRequest, "geçersiz öğe"))?;
        let entry = self
            .vault
            .as_ref()
            .and_then(|vault| vault.entry(id))
            .ok_or_else(|| Response::error(ErrorCode::NotFound, "öğe bulunamadı"))?;
        let allowed = match placement(&entry.overview, url) {
            Some(Place::Here) => true,
            Some(Place::Nearby) => wide,
            None => false,
        };
        if entry.overview.trashed || !allowed {
            return Err(Response::error(ErrorCode::WrongSite, "Bu öğe bu siteye ait değil"));
        }
        Ok(id)
    }

    /// Whether the person asked never to be offered saving on this page's site.
    fn never_saves(&self, url: &str) -> bool {
        self.settings.never_save.contains(&registrable_domain(url))
    }

    /// The login for this site with this username, with its secrets.
    fn find_login(&self, url: &str, username: &SecretString) -> Option<(ItemId, Details)> {
        let vault = self.vault.as_ref()?;
        vault.entries().iter().find_map(|entry| {
            let overview = &entry.overview;
            let candidate = overview.kind == ItemKind::Login
                && !overview.trashed
                && placement(overview, url) == Some(Place::Here);
            if !candidate {
                return None;
            }
            let details = vault.details(entry.id).ok()?;
            let saved_name = details.username.as_ref().map(SecretString::expose).unwrap_or_default();
            (saved_name == username.expose()).then_some((entry.id, details))
        })
    }

    fn save_from_browser(
        &mut self,
        url: &str,
        title: &str,
        username: SecretString,
        password: SecretString,
        cx: &mut Context<Self>,
    ) -> Response {
        if password.is_empty() || !is_web(url) {
            return Response::error(ErrorCode::BadRequest, "eksik bilgi");
        }
        // Same site and same username: this is a password change.
        let existing = self.find_login(url, &username);
        let Some(vault) = self.vault.as_mut() else {
            return Response::error(ErrorCode::Locked, "Keycove kilitli");
        };
        let result = match existing {
            Some((id, mut details)) => {
                if details.password.as_ref().map(SecretString::expose) == Some(password.expose()) {
                    return Response::Saved {
                        item: id.to_string(),
                        updated: false,
                    };
                }
                if let Some(old) = details.password.take() {
                    details.password_history.push(PastPassword {
                        password: old,
                        replaced_at: keycove_core::now_ms(),
                    });
                }
                details.password = Some(password);
                let overview = vault.entry(id).map(|entry| entry.overview.clone());
                match overview {
                    Some(overview) => vault.update(id, overview, Some(&details)).map(|()| (id, true)),
                    None => return Response::error(ErrorCode::NotFound, "öğe bulunamadı"),
                }
            }
            None => {
                let name = if title.trim().is_empty() { site_name(url) } else { title.trim().to_owned() };
                let mut overview = Overview::new(ItemKind::Login, name);
                overview.urls = vec![origin(url)];
                // Like the "+" in the popup: offered on the subdomain it was saved from.
                UrlMatch::Host.stamp(&mut overview.extra);
                overview.subtitle = username.expose().to_owned();
                let details = Details {
                    username: (!username.is_empty()).then_some(username),
                    password: Some(password),
                    ..Details::default()
                };
                vault.add(overview, &details).map(|id| (id, false))
            }
        };
        match result {
            Ok((id, updated)) => {
                let title = vault.entry(id).map(|entry| entry.overview.title.clone()).unwrap_or_default();
                self.notify_toast(
                    if updated {
                        format!("{title}: parola tarayıcıdan güncellendi")
                    } else {
                        format!("{title} tarayıcıdan kaydedildi")
                    },
                    cx,
                );
                Response::Saved {
                    item: id.to_string(),
                    updated,
                }
            }
            Err(error) => Response::error(ErrorCode::Failed, error.to_string()),
        }
    }
}

fn is_web(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://")) && url.len() <= 2048
}

/// `https://accounts.example.com/login?x` → `https://accounts.example.com`
pub(super) fn origin(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("https", url));
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    format!("{scheme}://{host}")
}

/// Never a login kept for an encrypted (https) address on an unencrypted (http) page, where
/// anyone on the network could read or change what is filled.
fn scheme_ok(saved: &str, page: &str) -> bool {
    let secure = |url: &str| url.trim_start().get(..8).is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"));
    let plain = |url: &str| url.trim_start().get(..7).is_some_and(|scheme| scheme.eq_ignore_ascii_case("http://"));
    !(secure(saved) && plain(page))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Within what the login is limited to: offered and filled.
    Here,
    /// Elsewhere on the same site: shown only when asked for.
    Nearby,
}

/// Where a login stands for a page; None when it belongs to another site.
fn placement(overview: &Overview, page: &str) -> Option<Place> {
    let mode = UrlMatch::of(overview);
    let urls = || overview.urls.iter().filter(|saved| scheme_ok(saved, page));
    if urls().any(|saved| mode.matches(saved, page)) {
        Some(Place::Here)
    } else if urls().any(|saved| same_site(saved, page)) {
        Some(Place::Nearby)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{Place, placement};
    use keycove_core::model::{ItemKind, Overview, UrlMatch};

    fn login(url: &str, mode: UrlMatch) -> Overview {
        let mut overview = Overview::new(ItemKind::Login, "x");
        overview.urls = vec![url.to_owned()];
        mode.stamp(&mut overview.extra);
        overview
    }

    #[test]
    fn keeps_https_logins_off_http_pages() {
        let domain = login("https://github.com", UrlMatch::Domain);
        assert_eq!(placement(&domain, "https://github.com/login"), Some(Place::Here));
        assert_eq!(placement(&domain, "http://github.com/login"), None);
        assert_eq!(placement(&login("github.com", UrlMatch::Domain), "http://github.com"), Some(Place::Here));
        assert_eq!(placement(&domain, "https://evil.com"), None);
    }

    #[test]
    fn narrow_logins_are_nearby_elsewhere_on_the_site() {
        let host = login("https://mail.example.com", UrlMatch::Host);
        assert_eq!(placement(&host, "https://mail.example.com/inbox"), Some(Place::Here));
        assert_eq!(placement(&host, "https://shop.example.com"), Some(Place::Nearby));
        let prefix = login("https://example.com/admin", UrlMatch::Prefix);
        assert_eq!(placement(&prefix, "https://example.com/admin/x"), Some(Place::Here));
        assert_eq!(placement(&prefix, "https://example.com/blog"), Some(Place::Nearby));
        assert_eq!(placement(&prefix, "https://other.com/admin"), None);
    }
}
