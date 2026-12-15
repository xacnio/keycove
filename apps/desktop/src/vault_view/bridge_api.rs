//! Answers browser requests that need the open vault.

use super::VaultView;
use gpui::Context;
use keycove_bridge::{ErrorCode, LoginSummary, Request, Response, SaveState};
use keycove_core::model::{Details, ItemKind, Overview, PastPassword, same_site, site_name};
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
            Request::List { url } => {
                let mut items: Vec<_> = vault
                    .entries()
                    .iter()
                    .filter(|entry| {
                        let overview = &entry.overview;
                        overview.kind == ItemKind::Login
                            && !overview.trashed
                            && overview.urls.iter().any(|saved| fits(saved, &url))
                    })
                    .collect();
                items.sort_by_key(|entry| {
                    (
                        !entry.overview.favorite,
                        std::cmp::Reverse(entry.overview.used_at.unwrap_or(0)),
                    )
                });
                Response::Logins {
                    items: items
                        .into_iter()
                        .map(|entry| LoginSummary {
                            id: entry.id.to_string(),
                            title: entry.overview.title.clone(),
                            username: entry.overview.subtitle.clone(),
                            has_totp: entry.overview.has_totp,
                            favorite: entry.overview.favorite,
                        })
                        .collect(),
                }
            }
            Request::Fill { url, item } => {
                let id = match self.checked_item(&url, &item) {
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
            Request::Totp { url, item } => {
                let id = match self.checked_item(&url, &item) {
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
            Request::Generate { rules } => {
                use keycove_core::generator::PasswordRules;
                let rules = rules.map_or_else(PasswordRules::default, |rules| PasswordRules {
                    length: rules.length.clamp(PasswordRules::MIN_LENGTH, PasswordRules::MAX_LENGTH),
                    lowercase: rules.lowercase,
                    uppercase: rules.uppercase,
                    digits: rules.digits,
                    symbols: rules.symbols,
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

    /// The item, if it exists and belongs to the page's site.
    fn checked_item(&self, url: &str, item: &str) -> Result<ItemId, Response> {
        let id = parse_id(item).ok_or_else(|| Response::error(ErrorCode::BadRequest, "geçersiz öğe"))?;
        let entry = self
            .vault
            .as_ref()
            .and_then(|vault| vault.entry(id))
            .ok_or_else(|| Response::error(ErrorCode::NotFound, "öğe bulunamadı"))?;
        if entry.overview.trashed || !entry.overview.urls.iter().any(|saved| fits(saved, url)) {
            return Err(Response::error(ErrorCode::WrongSite, "Bu öğe bu siteye ait değil"));
        }
        Ok(id)
    }

    /// The login for this site with this username, with its secrets.
    fn find_login(&self, url: &str, username: &SecretString) -> Option<(ItemId, Details)> {
        let vault = self.vault.as_ref()?;
        vault.entries().iter().find_map(|entry| {
            let overview = &entry.overview;
            let candidate = overview.kind == ItemKind::Login
                && !overview.trashed
                && overview.urls.iter().any(|saved| fits(saved, url));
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
        if password.is_empty() || !(url.starts_with("https://") || url.starts_with("http://")) {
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

impl VaultView {
    /// The extension's "+": a new login for the page, typed and saved in Keycove itself so the
    /// secrets never pass through the browser.
    pub fn new_login_from_browser(&mut self, url: &str, window: &mut gpui::Window, cx: &mut Context<Self>) -> Response {
        if !(url.starts_with("https://") || url.starts_with("http://")) || url.len() > 2048 {
            return Response::error(ErrorCode::BadRequest, "geçersiz adres");
        }
        if self.editor.is_some() {
            self.notify_toast("Önce açık düzenlemeyi kaydet ya da kapat".to_owned(), cx);
            return Response::error(ErrorCode::Failed, "Keycove'da açık bir düzenleme var");
        }
        self.set_category(super::Category::Kind(ItemKind::Login), cx);
        self.open_editor_for(None, ItemKind::Login, window, cx);
        if let Some(editor) = self.editor.clone() {
            let (title, origin) = (site_name(url), origin(url));
            editor.update(cx, |editor, cx| editor.prefill_login(&title, &origin, window, cx));
        }
        cx.notify();
        Response::Ok
    }
}

/// `https://accounts.example.com/login?x` → `https://accounts.example.com`
fn origin(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("https", url));
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    format!("{scheme}://{host}")
}

/// Whether a login saved for `saved` belongs on the page `page`: the same site, and never a
/// login kept for an encrypted (https) address on an unencrypted (http) page, where anyone on the
/// network could read or change what is filled.
fn fits(saved: &str, page: &str) -> bool {
    let secure = |url: &str| url.trim_start().get(..8).is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"));
    let plain = |url: &str| url.trim_start().get(..7).is_some_and(|scheme| scheme.eq_ignore_ascii_case("http://"));
    same_site(saved, page) && !(secure(saved) && plain(page))
}

#[cfg(test)]
mod tests {
    use super::fits;

    #[test]
    fn keeps_https_logins_off_http_pages() {
        assert!(fits("https://github.com", "https://github.com/login"));
        assert!(fits("github.com", "http://github.com/login"));
        assert!(fits("http://router.local", "http://router.local/admin"));
        assert!(!fits("https://github.com", "http://github.com/login"));
        assert!(!fits("https://github.com", "https://evil.com"));
    }
}
