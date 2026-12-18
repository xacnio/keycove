//! Answers browser requests that need the open vault.

use keycove_i18n::{t, tr};
use super::VaultView;
use gpui::Context;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use keycove_bridge::{ErrorCode, LoginSummary, PasskeySummary, Request, Response};
use keycove_core::passkey;
use keycove_core::model::{
    BackupCode,
    Details, ItemKind, Overview, PastPassword, UrlMatch, host_of, page_address, registrable_domain, same_site,
    site_name,
};
use keycove_core::totp::Totp;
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
            return Response::error(ErrorCode::Locked, t("Keycove is locked"));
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
                // The same order autofill picks in, so the first one is the one it fills.
                items.sort_by_key(|(entry, nearby)| {
                    (
                        *nearby,
                        std::cmp::Reverse(specificity(&entry.overview, &url)),
                        // The order the person put the site's logins in.
                        entry.overview.rank_key(),
                        std::cmp::Reverse(entry.overview.used_at.unwrap_or(0)),
                        !entry.overview.favorite,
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
                            icon: entry.overview.icon().map(str::to_owned),
                            icon_style: entry
                                .overview
                                .icon()
                                .and_then(crate::site_icon::look)
                                .map(|look| look.key().to_owned())
                                .unwrap_or_default(),
                        })
                        .collect(),
                }
            }
            Request::Fill { url, item, wide, icon } => {
                let id = match self.checked_item(&url, &item, wide) {
                    Ok(id) => id,
                    Err(response) => return response,
                };
                let Some(vault) = self.vault.as_mut() else {
                    return Response::error(ErrorCode::Locked, t("Keycove is locked"));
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
                // A login saved before icons, or typed in Keycove: it takes the page's icon now.
                let lacks_icon = vault.entry(id).is_some_and(|entry| entry.overview.icon().is_none());
                if lacks_icon && let Some(icon) = icon.as_deref().and_then(crate::site_icon::from_browser) {
                    self.give_icon(id, &icon, false, cx);
                }
                self.notify_toast(tr!("Filled {title} in the browser", title), cx);
                Response::Credentials {
                    username: details.username.as_ref().map(SecretString::try_clone),
                    password: details.password.as_ref().map(SecretString::try_clone),
                    totp,
                }
            }
            Request::SiteIcon { url, icon } => {
                let Some(icon) = crate::site_icon::from_browser(&icon) else { return Response::Ok };
                // Only the logins that belong on this page and have no icon: one left out for the
                // site's other pages, or one with its own icon, keeps what it has.
                let bare: Vec<ItemId> = vault
                    .entries()
                    .iter()
                    .filter(|entry| {
                        entry.overview.kind == ItemKind::Login
                            && !entry.overview.trashed
                            && entry.overview.icon().is_none()
                            && placement(&entry.overview, &url) == Some(Place::Here)
                    })
                    .map(|entry| entry.id)
                    .collect();
                for id in bare {
                    self.give_icon(id, &icon, false, cx);
                }
                Response::Ok
            }
            Request::AutoFill { url } => {
                if !is_web(&url) {
                    return Response::error(ErrorCode::BadRequest, t("Invalid URL"));
                }
                // Several accounts can belong here: the one saved for this very address wins, then
                // this subdomain, then the whole site; among equals the one used last, then a
                // favourite. Picking another from the menu makes it the last used, so it comes
                // next time. Logins with autofill off are only ever filled from the menu.
                let chosen = vault
                    .entries()
                    .iter()
                    .filter(|entry| {
                        let overview = &entry.overview;
                        overview.kind == ItemKind::Login
                            && !overview.trashed
                            && overview.autofill()
                            && placement(overview, &url) == Some(Place::Here)
                    })
                    .max_by_key(|entry| {
                        let overview = &entry.overview;
                        (specificity(overview, &url), overview.used_at.unwrap_or(0), overview.favorite)
                    });
                let Some(chosen) = chosen else {
                    return Response::error(ErrorCode::NotFound, t("No login available for autofill"));
                };
                match vault.details(chosen.id) {
                    Ok(details) => Response::Credentials {
                        username: details.username.as_ref().map(SecretString::try_clone),
                        password: details.password.as_ref().map(SecretString::try_clone),
                        totp: None,
                    },
                    Err(error) => Response::error(ErrorCode::Failed, error.to_string()),
                }
            }
            Request::Totp { url, item, wide } => {
                let id = match self.checked_item(&url, &item, wide) {
                    Ok(id) => id,
                    Err(response) => return response,
                };
                let Some(vault) = self.vault.as_ref() else {
                    return Response::error(ErrorCode::Locked, t("Keycove is locked"));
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
                    None => Response::error(ErrorCode::NotFound, t("This item has no Authenticator")),
                }
            }
            Request::OfferSave { url, username, password, icon } => {
                if password.is_empty() || !is_web(&url) || username.expose().len() > 256 {
                    return Response::error(ErrorCode::BadRequest, t("Missing information"));
                }
                if let Some(update) = self.save_state(&url, &username, &password) {
                    let icon = icon.as_deref().and_then(crate::site_icon::from_browser);
                    self.offer_save(url, username, password, icon, update, cx);
                }
                Response::Ok
            }
            Request::OfferTotp { url, uri, secret, icon } => {
                if !is_web(&url) {
                    return Response::error(ErrorCode::BadRequest, t("Missing information"));
                }
                let totp = if let Some(uri) = uri {
                    Totp::from_uri(uri.expose()).ok()
                } else if let Some(secret) = secret {
                    // Typed keys are long; a short run of letters is more likely just a word.
                    Totp::from_secret(secret.expose()).ok().filter(|totp| totp.secret.len() >= 16)
                } else {
                    None
                };
                let Some(totp) = totp else {
                    return Response::error(ErrorCode::NotFound, t("Setup key not found"));
                };
                if !self.totp_known(&totp) {
                    let icon = icon.as_deref().and_then(crate::site_icon::from_browser);
                    self.offer_totp(url, totp, icon, cx);
                }
                Response::Ok
            }
            Request::BackupCodes { url, codes } => {
                if !is_web(&url) || codes.is_empty() || codes.len() > 4096 {
                    return Response::error(ErrorCode::BadRequest, t("Missing information"));
                }
                self.receive_backup_codes(&url, codes, cx);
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
                    return Response::error(ErrorCode::BadRequest, t("No text to copy"));
                }
                self.copy_from_browser(text.expose(), cx);
                Response::Ok
            }
            Request::CodeList { url } => match self.answer_browser(Request::List { url, wide: false }, cx) {
                Response::Logins { items } => Response::Logins {
                    items: items.into_iter().filter(|item| item.has_totp).collect(),
                },
                other => other,
            },
            Request::PasskeyList { rp_id } => {
                let Some(rp_id) = passkey::normalize_rp_id(&rp_id) else {
                    return Response::error(ErrorCode::BadRequest, t("Missing information"));
                };
                Response::Passkeys {
                    items: self
                        .passkeys_for(&rp_id)
                        .into_iter()
                        .map(|(id, title, passkey)| PasskeySummary {
                            id: id.to_string(),
                            title,
                            user_name: passkey.user_name.clone(),
                            credential_id: STANDARD.encode(&passkey.credential_id),
                            user_handle: STANDARD.encode(&passkey.user_handle),
                        })
                        .collect(),
                }
            }
            Request::PasskeyAssert { rp_id, item, credential_id, client_data_hash } => {
                let (Some(rp_id), Some(hash)) = (passkey::normalize_rp_id(&rp_id), STANDARD.decode(client_data_hash.trim()).ok())
                else {
                    return Response::error(ErrorCode::BadRequest, t("Missing information"));
                };
                let wanted = credential_id.as_deref().and_then(passkey::decode);
                let chosen = self.passkeys_for(&rp_id).into_iter().find(|(id, _, passkey)| {
                    item.as_deref().is_some_and(|item| item == id.to_string())
                        || wanted.as_ref().is_some_and(|wanted| *wanted == passkey.credential_id)
                });
                let Some((id, _, passkey)) = chosen else {
                    return Response::error(ErrorCode::NotFound, t("No passkey for this site"));
                };
                let assertion = passkey.assert(&hash);
                if let Some(vault) = self.vault.as_mut() {
                    let _ = vault.edit_overview(id, |overview| overview.used_at = Some(keycove_core::now_ms()));
                }
                let site = passkey.rp_id.clone();
                self.notify_toast(tr!("Signed in to {site} with a passkey", site), cx);
                Response::PasskeyAssertion {
                    credential_id: STANDARD.encode(&passkey.credential_id),
                    user_handle: STANDARD.encode(&passkey.user_handle),
                    authenticator_data: STANDARD.encode(&assertion.authenticator_data),
                    signature: STANDARD.encode(&assertion.signature),
                }
            }
            Request::PasskeyCreate { rp_id, user_name, display_name, user_handle, client_data_hash: _ } => {
                let handle = STANDARD.decode(user_handle.trim()).ok().or_else(|| passkey::decode(&user_handle));
                let valid = user_name.len() <= 256 && display_name.len() <= 256;
                let (Some(handle), true) = (handle, valid) else {
                    return Response::error(ErrorCode::BadRequest, t("Missing information"));
                };
                let made = passkey::Passkey::generate(&rp_id, &user_name, &display_name, &handle)
                    .and_then(|made| made.to_item().map(|item| (made, item)));
                let (made, (overview, details)) = match made {
                    Ok(made) => made,
                    Err(error) => return Response::error(ErrorCode::BadRequest, error.to_string()),
                };
                let Some(vault) = self.vault.as_mut() else {
                    return Response::error(ErrorCode::Locked, t("Keycove is locked"));
                };
                if let Err(error) = vault.add(overview, &details) {
                    return Response::error(ErrorCode::Failed, error.to_string());
                }
                let site = made.rp_id.clone();
                self.notify_toast(tr!("Saved a passkey for {site}", site), cx);
                cx.notify();
                Response::PasskeyRegistration {
                    credential_id: STANDARD.encode(&made.credential_id),
                    attestation_object: STANDARD.encode(made.attestation_object()),
                }
            }
            _ => Response::error(ErrorCode::BadRequest, t("Unexpected request")),
        }
    }

    /// The passkeys saved for a relying party that can sign: (item, title, passkey).
    fn passkeys_for(&self, rp_id: &str) -> Vec<(ItemId, String, passkey::Passkey)> {
        let Some(vault) = self.vault.as_ref() else {
            return Vec::new();
        };
        let mut found: Vec<_> = vault
            .entries()
            .iter()
            .filter(|entry| entry.overview.kind == ItemKind::Passkey && !entry.overview.trashed)
            .filter_map(|entry| {
                let details = vault.details(entry.id).ok()?;
                let passkey = passkey::Passkey::from_item(&entry.overview, &details)?;
                passkey::matches(&passkey.rp_id, rp_id).then(|| (entry.id, entry.overview.title.clone(), passkey, entry.overview.used_at))
            })
            .collect();
        // The one used last first.
        found.sort_by_key(|(_, _, _, used)| std::cmp::Reverse(used.unwrap_or(0)));
        found.into_iter().map(|(id, title, passkey, _)| (id, title, passkey)).collect()
    }

    /// The item, if it exists and belongs on the page; with `wide`, anywhere on the page's site.
    fn checked_item(&self, url: &str, item: &str, wide: bool) -> Result<ItemId, Response> {
        let id = parse_id(item).ok_or_else(|| Response::error(ErrorCode::BadRequest, t("Invalid item")))?;
        let entry = self
            .vault
            .as_ref()
            .and_then(|vault| vault.entry(id))
            .ok_or_else(|| Response::error(ErrorCode::NotFound, t("Item not found")))?;
        let allowed = match placement(&entry.overview, url) {
            Some(Place::Here) => true,
            Some(Place::Nearby) => wide,
            None => false,
        };
        if entry.overview.trashed || !allowed {
            return Err(Response::error(ErrorCode::WrongSite, t("This item doesn’t belong to this site")));
        }
        Ok(id)
    }

    /// What saving a typed login would do: `Some(false)` adds it, `Some(true)` updates the
    /// password of the saved one, `None` has nothing to ask (saved as typed, or the person said
    /// "never on this site", which stops new logins but not password updates).
    pub(super) fn save_state(&self, url: &str, username: &SecretString, password: &SecretString) -> Option<bool> {
        match self.find_login(url, username) {
            None => (!self.never_saves(url)).then_some(false),
            Some((_, details)) => {
                (details.password.as_ref().map(SecretString::expose) != Some(password.expose())).then_some(true)
            }
        }
    }

    /// Whether the person asked never to be offered saving on this page's site.
    pub(super) fn never_saves(&self, url: &str) -> bool {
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

    /// Stores a login the person agreed to save in the save window: a new one, or the new
    /// password of the saved login with this site and username.
    pub(super) fn save_from_browser(
        &mut self,
        url: &str,
        username: SecretString,
        password: SecretString,
        icon: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if password.is_empty() || !is_web(url) {
            return Err(t("Password is empty").into());
        }
        // Same site and same username: this is a password change.
        let existing = self.find_login(url, &username);
        let Some(vault) = self.vault.as_mut() else {
            return Err(t("Keycove is locked").into());
        };
        let result = match existing {
            Some((_, details)) if details.password.as_ref().map(SecretString::expose) == Some(password.expose()) => {
                return Ok(());
            }
            Some((id, mut details)) => {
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
                    None => return Err(t("Item not found").into()),
                }
            }
            None => {
                let mut overview = Overview::new(ItemKind::Login, site_name(url));
                // The whole page address: the login can later be narrowed to it.
                overview.urls = vec![page_address(url)];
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
                if let Some(icon) = icon {
                    self.give_icon(id, icon, true, cx);
                }
                self.notify_toast(
                    if updated {
                        tr!("{title}: password updated from the browser", title)
                    } else {
                        tr!("Saved {title} from the browser", title)
                    },
                    cx,
                );
                cx.notify();
                Ok(())
            }
            Err(error) => Err(error.to_string()),
        }
    }
}

/// A login a two-factor key set up on a page can be kept with.
pub(super) struct TotpTarget {
    pub id: ItemId,
    pub title: String,
    pub username: String,
    /// The login already has another key, which this one replaces.
    pub replaces: bool,
}

impl VaultView {
    /// Whether this key is already kept, or was already offered since the vault was opened
    /// (pages show the QR code and the typed key together, and redraw them).
    fn totp_known(&mut self, totp: &Totp) -> bool {
        let fingerprint = totp_fingerprint(totp);
        if self.offered_totps.contains(&fingerprint) {
            return true;
        }
        let Some(vault) = self.vault.as_ref() else {
            return true;
        };
        vault
            .entries()
            .iter()
            .filter(|entry| entry.overview.has_totp && !entry.overview.trashed)
            .any(|entry| {
                vault
                    .details(entry.id)
                    .ok()
                    .and_then(|details| details.totp)
                    .is_some_and(|saved| saved.secret.expose() == totp.secret.expose())
            })
    }

    /// Notes a key as offered, so the page cannot ask again.
    pub(super) fn note_totp_offered(&mut self, totp: &Totp) {
        self.offered_totps.insert(totp_fingerprint(totp));
    }

    /// The logins on `url` a key set up there can go with, the likeliest first: the one named
    /// like the key's account, then in the order the browser offers them.
    pub(super) fn totp_targets(&self, url: &str, account: Option<&str>) -> Vec<TotpTarget> {
        let Some(vault) = self.vault.as_ref() else {
            return Vec::new();
        };
        let mut logins: Vec<_> = vault
            .entries()
            .iter()
            .filter(|entry| entry.overview.kind == ItemKind::Login && !entry.overview.trashed)
            .filter(|entry| placement(&entry.overview, url) == Some(Place::Here))
            .collect();
        let account = account.map(|account| account.trim().to_lowercase()).filter(|account| !account.is_empty());
        logins.sort_by_key(|entry| {
            (
                account.as_deref() != Some(entry.overview.subtitle.trim().to_lowercase().as_str()),
                std::cmp::Reverse(specificity(&entry.overview, url)),
                std::cmp::Reverse(entry.overview.used_at.unwrap_or(0)),
                !entry.overview.favorite,
            )
        });
        logins
            .into_iter()
            .map(|entry| TotpTarget {
                id: entry.id,
                title: entry.overview.title.clone(),
                username: entry.overview.subtitle.clone(),
                replaces: entry.overview.has_totp,
            })
            .collect()
    }

    /// Keeps a key the person agreed to in the offer window: with `login`, or as an
    /// authenticator of its own.
    pub(super) fn save_totp_from_browser(
        &mut self,
        url: &str,
        login: Option<ItemId>,
        totp: Totp,
        backup_codes: Option<SecretString>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        // The login must still belong on the page: the window may have stayed open a while.
        if let Some(id) = login {
            let fits = self.vault.as_ref().and_then(|vault| vault.entry(id)).is_some_and(|entry| {
                entry.overview.kind == ItemKind::Login
                    && !entry.overview.trashed
                    && placement(&entry.overview, url) == Some(Place::Here)
            });
            if !fits {
                return Err(t("This login no longer belongs to this site").into());
            }
        }
        let Some(vault) = self.vault.as_mut() else {
            return Err(t("Keycove is locked").into());
        };
        let (id, toast) = match login {
            Some(id) => {
                let mut details = vault.details(id).map_err(|error| error.to_string())?;
                details.totp = Some(totp);
                // New codes come with a new key; without new ones the saved ones stay.
                if let Some(codes) = &backup_codes {
                    details.backup_codes = BackupCode::parse(codes.expose(), &details.backup_codes);
                }
                let mut overview = vault.entry(id).ok_or(t("Login not found"))?.overview.clone();
                overview.has_totp = true;
                let title = overview.title.clone();
                vault.update(id, overview, Some(&details)).map_err(|error| error.to_string())?;
                (id, tr!("{title}: added two-step verification", title))
            }
            None => {
                let title = totp
                    .issuer
                    .clone()
                    .filter(|issuer| !issuer.trim().is_empty())
                    .unwrap_or_else(|| site_name(url));
                let mut overview = Overview::new(ItemKind::Authenticator, title.clone());
                overview.subtitle = totp.account.clone().unwrap_or_default();
                overview.urls = vec![page_address(url)];
                overview.has_totp = true;
                let details = Details {
                    totp: Some(totp),
                    backup_codes: backup_codes.map(|codes| BackupCode::parse(codes.expose(), &[])).unwrap_or_default(),
                    ..Details::default()
                };
                let id = vault.add(overview, &details).map_err(|error| error.to_string())?;
                (id, tr!("Added {title} as an Authenticator", title))
            }
        };
        // Codes the site hands out after the key is set up are offered for this item.
        self.recent_totp = Some((registrable_domain(url), id, std::time::Instant::now()));
        if self.category == super::Category::Authenticator {
            self.load_authenticators(cx);
        } else if self.selected == Some(id) {
            self.select(Some(id), cx);
        }
        self.notify_toast(toast, cx);
        cx.notify();
        Ok(())
    }
}

/// Tells keys apart without keeping them: a hash of the key.
fn totp_fingerprint(totp: &Totp) -> String {
    use sha2::{Digest, Sha256};
    keycove_bridge::to_hex(&Sha256::digest(totp.secret.expose().as_bytes()))
}

fn is_web(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://")) && url.len() <= 2048
}

/// How narrowly a login that belongs on `page` was saved for it: a full address (the longer
/// the closer), a subdomain, or the whole site.
fn specificity(overview: &Overview, page: &str) -> usize {
    let mode = UrlMatch::of(overview);
    match mode {
        UrlMatch::Domain => 1,
        UrlMatch::Host => 2,
        UrlMatch::Prefix => {
            3 + overview
                .urls
                .iter()
                .filter(|saved| scheme_ok(saved, page) && mode.matches(saved, page))
                .map(|saved| page_address(saved).len())
                .max()
                .unwrap_or(0)
        }
    }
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
    fn the_narrowest_login_is_filled_first() {
        use super::specificity;
        let page = "https://mail.example.com/admin/users";
        let site = login("https://example.com", UrlMatch::Domain);
        let host = login("https://mail.example.com", UrlMatch::Host);
        let admin = login("https://mail.example.com/admin", UrlMatch::Prefix);
        let users = login("https://mail.example.com/admin/users", UrlMatch::Prefix);
        let ranks = [&site, &host, &admin, &users].map(|overview| specificity(overview, page));
        assert!(ranks.windows(2).all(|pair| pair[0] < pair[1]), "{ranks:?}");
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
