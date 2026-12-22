// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Browser bridge requests that need the open vault.

use keycove_i18n::{t, tr};
use super::VaultView;
use gpui::Context;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use keycove_bridge::{ErrorCode, LoginSummary, PasskeyOptions, PasskeySummary, Request, Response};
use keycove_core::matching::{self, Options, Place, Reason, Target, Want};
use keycove_core::capture::{self, Offer};
use keycove_core::passkey;
use keycove_core::model::{
    BackupCode,
    Details, ItemKind, Overview, host_of, page_address,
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

fn login_summary(entry: &keycove_core::vault::Entry, nearby: bool) -> LoginSummary {
    LoginSummary {
        id: entry.id.to_string(),
        title: entry.overview.title.clone(),
        username: entry.overview.subtitle.clone(),
        has_totp: entry.overview.has_totp,
        favorite: entry.overview.favorite,
        nearby,
        host: entry.overview.urls.first().map(|saved| host_of(saved)).unwrap_or_default(),
        icon: entry.overview.icon().map(str::to_owned),
        // Shared rule (`keycove_drive::site_icon::look`); inset is sent as empty.
        icon_style: entry
            .overview
            .icon()
            .and_then(crate::site_icon::look)
            .filter(|look| *look != crate::site_icon::Look::Inset)
            .map(|look| look.key().to_owned())
            .unwrap_or_default(),
    }
}

/// Standard base64; base64url is accepted too.
fn decode_binary(text: &str) -> Option<Vec<u8>> {
    STANDARD.decode(text.trim()).ok().or_else(|| passkey::decode(text))
}

impl VaultView {
    /// `options`: optional passkey request fields carried on the envelope.
    pub fn answer_browser(&mut self, request: Request, options: &PasskeyOptions, cx: &mut Context<Self>) -> Response {
        let Some(vault) = self.vault.as_ref() else {
            return Response::error(ErrorCode::Locked, t("Keycove is locked"));
        };
        match request {
            Request::List { url, wide } => {
                // Shared ranking (`keycove_core::matching`): the first one is what autofill fills.
                Response::Logins {
                    items: matching::rank(vault.entries(), &Target::page(&url), Options { want: Want::Logins, wide })
                        .into_iter()
                        .map(|ranked| login_summary(ranked.entry, ranked.fit.reason == Reason::Nearby))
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
                let _ = vault.record_use(id);
                let title = vault.entry(id).map(|entry| entry.overview.title.clone()).unwrap_or_default();
                // A login without an icon takes the page's.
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
                // Only icon-less logins that belong on this page; others keep what they have.
                let bare: Vec<ItemId> = vault
                    .entries()
                    .iter()
                    .filter(|entry| {
                        entry.overview.kind == ItemKind::Login
                            && entry.overview.active()
                            && entry.overview.icon().is_none()
                            && matching::placement(&entry.overview, &url) == Some(Place::Here)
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
                if !self.settings.fill_on_load {
                    return Response::error(ErrorCode::NotFound, t("Filling on page load is off"));
                }
                // Several accounts may fit: take the first in menu order (exact URL, subdomain, site, then user
                // order, last used, favourite). Picking another makes it last used. Autofill-off logins are
                // filled from the menu only.
                let chosen = matching::autofill_choice(vault.entries(), &url);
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
                // A login on the page, or an item `CodeList` offered (standalone authenticators have no URL).
                let checked = self.checked_item(&url, &item, wide).or_else(|refused| self.listed_code(&url, &item, wide).ok_or(refused));
                let id = match checked {
                    Ok(id) => id,
                    Err(response) => return response,
                };
                let Some(vault) = self.vault.as_ref() else {
                    return Response::error(ErrorCode::Locked, t("Keycove is locked"));
                };
                // Offered by its name only, which any site can have: once the user agrees in our own
                // window, it belongs to this site's address.
                if let Some(entry) = vault.entry(id)
                    && matching::doubt(&entry.overview, &[url.as_str()], None, Want::Codes) == Some(matching::Doubt::SiteName)
                {
                    let title = entry.overview.title.clone();
                    self.ask_code_site(url, id, title, cx);
                    return Response::error(ErrorCode::Denied, t("Confirm the site in Keycove’s window, then pick the code again"));
                }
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
                    // Real keys are long; a short run of letters is more likely just a word.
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
                // Without page rules, the profile's generator options.
                let rules = rules.map_or_else(crate::store::generator_options, |rules| PasswordRules {
                    length: PasswordRules::clamp_length(rules.length),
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
            // Every item with a code for the page, standalone authenticators included (as phone AutoFill).
            Request::CodeList { url } => Response::Logins {
                items: matching::rank(vault.entries(), &Target::page(&url), Options { want: Want::Codes, wide: false })
                    .into_iter()
                    .map(|ranked| login_summary(ranked.entry, ranked.fit.reason == Reason::Nearby))
                    .collect(),
            },
            Request::PasskeyList { rp_id } => {
                let Some(rp_id) = passkey::normalize_rp_id(&rp_id) else {
                    return Response::error(ErrorCode::BadRequest, t("Missing information"));
                };
                Response::Passkeys {
                    items: passkey::find(vault, Some(&rp_id), &options.allowed_ids())
                        .into_iter()
                        .map(|found| PasskeySummary {
                            id: found.id.to_string(),
                            title: found.title,
                            user_name: found.passkey.user_name.clone(),
                            credential_id: STANDARD.encode(&found.passkey.credential_id),
                            user_handle: STANDARD.encode(&found.passkey.user_handle),
                        })
                        .collect(),
                }
            }
            Request::PasskeyAssert { rp_id, item, credential_id, client_data_hash } => {
                let item = match item.as_deref().map(parse_id) {
                    None => None,
                    Some(Some(id)) => Some(id),
                    Some(None) => return Response::error(ErrorCode::BadRequest, t("Invalid item")),
                };
                // Refuse undecodable credential ids: dropping one would let any of the site's passkeys answer.
                let wanted = match credential_id.as_deref().map(passkey::decode) {
                    None => None,
                    Some(Some(id)) => Some(id),
                    Some(None) => return Response::error(ErrorCode::BadRequest, t("Invalid request")),
                };
                let (Some(rp_id), Some(hash)) = (passkey::normalize_rp_id(&rp_id), decode_binary(&client_data_hash)) else {
                    return Response::error(ErrorCode::BadRequest, t("Missing information"));
                };
                let Some(vault) = self.vault.as_mut() else {
                    return Response::error(ErrorCode::Locked, t("Keycove is locked"));
                };
                // Shared rule: given both an item and a credential id, both must name the same passkey.
                let signed = match passkey::sign_in(vault, &rp_id, item, wanted.as_deref(), &hash, options.user_verified) {
                    Ok(signed) => signed,
                    Err(keycove_core::Error::NotFound) => return Response::error(ErrorCode::NotFound, t("No passkey for this site")),
                    Err(keycove_core::Error::InvalidPasskey("relying party")) => {
                        return Response::error(ErrorCode::WrongSite, t("This item doesn’t belong to this site"));
                    }
                    Err(keycove_core::Error::InvalidPasskey(_)) => return Response::error(ErrorCode::BadRequest, t("Missing information")),
                    Err(error) => return Response::error(ErrorCode::Failed, error.to_string()),
                };
                let site = signed.passkey.rp_id.clone();
                self.notify_toast(tr!("Signed in to {site} with a passkey", site), cx);
                Response::PasskeyAssertion {
                    credential_id: STANDARD.encode(&signed.passkey.credential_id),
                    user_handle: STANDARD.encode(&signed.passkey.user_handle),
                    authenticator_data: STANDARD.encode(&signed.assertion.authenticator_data),
                    signature: STANDARD.encode(&signed.assertion.signature),
                }
            }
            Request::PasskeyCreate { rp_id, user_name, display_name, user_handle, client_data_hash } => {
                let (Some(handle), Some(hash)) = (decode_binary(&user_handle), decode_binary(&client_data_hash)) else {
                    return Response::error(ErrorCode::BadRequest, t("Missing information"));
                };
                let excluded = options.excluded_ids();
                let new = passkey::NewPasskey {
                    rp_id: &rp_id,
                    user_name: &user_name,
                    display_name: &display_name,
                    user_handle: &handle,
                    client_data_hash: &hash,
                    algorithms: &options.algorithms,
                    excluded: &excluded,
                };
                let Some(vault) = self.vault.as_mut() else {
                    return Response::error(ErrorCode::Locked, t("Keycove is locked"));
                };
                let made = match passkey::register(vault, &new) {
                    Ok(made) => made,
                    Err(error) => {
                        let code = match error {
                            passkey::RegisterError::Excluded => ErrorCode::Denied,
                            passkey::RegisterError::Unsupported | passkey::RegisterError::Invalid(_) => ErrorCode::BadRequest,
                            passkey::RegisterError::Failed(_) => ErrorCode::Failed,
                        };
                        return Response::error(code, error.to_string());
                    }
                };
                let site = made.passkey.rp_id.clone();
                self.notify_toast(tr!("Saved a passkey for {site}", site), cx);
                cx.notify();
                Response::PasskeyRegistration {
                    credential_id: STANDARD.encode(&made.passkey.credential_id),
                    attestation_object: STANDARD.encode(made.passkey.attestation_object(options.user_verified)),
                }
            }
            _ => Response::error(ErrorCode::BadRequest, t("Unexpected request")),
        }
    }

    /// The item, if `CodeList` offers it for the page.
    fn listed_code(&self, url: &str, item: &str, wide: bool) -> Option<ItemId> {
        let id = parse_id(item)?;
        let vault = self.vault.as_ref()?;
        matching::rank(vault.entries(), &Target::page(url), Options { want: Want::Codes, wide })
            .iter()
            .any(|ranked| ranked.entry.id == id)
            .then_some(id)
    }

    /// The item, if it exists and belongs on the page; with `wide`, anywhere on its site.
    fn checked_item(&self, url: &str, item: &str, wide: bool) -> Result<ItemId, Response> {
        let id = parse_id(item).ok_or_else(|| Response::error(ErrorCode::BadRequest, t("Invalid item")))?;
        let entry = self
            .vault
            .as_ref()
            .and_then(|vault| vault.entry(id))
            .ok_or_else(|| Response::error(ErrorCode::NotFound, t("Item not found")))?;
        let allowed = match matching::placement(&entry.overview, url) {
            Some(Place::Here) => true,
            Some(Place::Nearby) => wide,
            None => false,
        };
        if !entry.overview.active() || !allowed {
            return Err(Response::error(ErrorCode::WrongSite, t("This item doesn’t belong to this site")));
        }
        Ok(id)
    }

    /// `capture::offer`: `Some(false)` adds, `Some(true)` updates the password, `None` asks nothing
    /// (already saved, or never-save site, which blocks new logins but not password updates).
    pub(super) fn save_state(&self, url: &str, username: &SecretString, password: &SecretString) -> Option<bool> {
        match self.save_kind(url, username.expose(), password.expose())? {
            SaveKind::Add => Some(false),
            SaveKind::Update(_) => Some(true),
            SaveKind::Same(_) => None,
        }
    }

    /// `capture::offer_on` with the affected login's title. `None`: locked, no password, or never-save.
    pub(super) fn save_kind(&self, url: &str, username: &str, password: &str) -> Option<SaveKind> {
        let vault = self.vault.as_ref()?;
        let pages = [url];
        let place = capture::Place { pages: &pages, app: None, app_name: None };
        // The vault's never-save list applies on its own.
        let offered = capture::offer_on(vault, &place, username, password, &[] as &[&str]).ok()?;
        let title = offered.existing_title.unwrap_or_default();
        match offered.offer {
            Offer::Add { .. } => Some(SaveKind::Add),
            Offer::Update { .. } => Some(SaveKind::Update(title)),
            Offer::Same { .. } => Some(SaveKind::Same(title)),
            Offer::Nothing => None,
        }
    }

    /// Saves a login confirmed in the save window (`capture::apply`): new, or a password update.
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
        // The vault's never-save list applies on its own.
        let never_save: &[&str] = &[];
        let Some(vault) = self.vault.as_mut() else {
            return Err(t("Keycove is locked").into());
        };
        let target = Target::page(url);
        let offer = capture::offer(vault, &target, None, username.expose(), password.expose(), never_save).map_err(|error| error.to_string())?;
        if matches!(offer, Offer::Same { .. }) {
            return Ok(());
        }
        let saved = capture::apply(vault, &target, None, None, username.expose(), password.expose(), never_save).map_err(|error| error.to_string())?;
        let Some(id) = saved else {
            return Ok(());
        };
        let title = vault.entry(id).map(|entry| entry.overview.title.clone()).unwrap_or_default();
        if let Some(icon) = icon {
            self.give_icon(id, icon, true, cx);
        }
        self.notify_toast(
            if matches!(offer, Offer::Update { .. }) {
                tr!("{title}: password updated from the browser", title)
            } else {
                tr!("Saved {title} from the browser", title)
            },
            cx,
        );
        cx.notify();
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SaveKind {
    Add,
    /// New password for the saved login with this title.
    Update(String),
    /// The saved login already has this password.
    Same(String),
}

/// A login a page's new 2FA key can be stored with.
pub(super) struct TotpTarget {
    pub id: ItemId,
    pub title: String,
    pub username: String,
    /// The login already has another key, which this one replaces.
    pub replaces: bool,
}

impl VaultView {
    /// Already stored, or offered since unlock (pages show QR and text key together and redraw).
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
            .filter(|entry| entry.overview.has_totp && entry.overview.active())
            .any(|entry| {
                vault
                    .details(entry.id)
                    .ok()
                    .and_then(|details| details.totp)
                    .is_some_and(|saved| saved.secret.expose() == totp.secret.expose())
            })
    }

    /// Marks a key offered so the page can't ask again.
    pub(super) fn note_totp_offered(&mut self, totp: &Totp) {
        self.offered_totps.insert(totp_fingerprint(totp));
    }

    /// Logins on `url` the key can go with: the one named like the key's account first.
    pub(super) fn totp_targets(&self, url: &str, account: Option<&str>) -> Vec<TotpTarget> {
        let Some(vault) = self.vault.as_ref() else {
            return Vec::new();
        };
        // Browser offer order (`keycove_core::matching`)...
        let mut logins: Vec<_> = matching::rank(vault.entries(), &Target::page(url), Options::default())
            .into_iter()
            .map(|ranked| ranked.entry)
            .collect();
        // ...with the account-named login first (stable sort keeps the rest).
        let account = account.map(|account| account.trim().to_lowercase()).filter(|account| !account.is_empty());
        logins.sort_by_key(|entry| account.as_deref() != Some(entry.overview.subtitle.trim().to_lowercase().as_str()));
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

    /// Stores a key confirmed in the offer window: on `login`, or as its own authenticator.
    pub(super) fn save_totp_from_browser(
        &mut self,
        url: &str,
        login: Option<ItemId>,
        totp: Totp,
        backup_codes: Option<SecretString>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        // The login must still belong on the page: the window may have stayed open.
        if let Some(id) = login {
            let fits = self.vault.as_ref().and_then(|vault| vault.entry(id)).is_some_and(|entry| {
                entry.overview.kind == ItemKind::Login
                    && entry.overview.active()
                    && matching::placement(&entry.overview, url) == Some(Place::Here)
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
                // New backup codes replace the saved ones; otherwise they stay.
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
        // Codes the site shows after setup are offered for this item.
        self.recent_totp = Some((super::totp_offer::origin(url), id, std::time::Instant::now()));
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

/// Hash of the key, to tell keys apart without storing them.
fn totp_fingerprint(totp: &Totp) -> String {
    use sha2::{Digest, Sha256};
    keycove_bridge::to_hex(&Sha256::digest(totp.secret.expose().as_bytes()))
}

fn is_web(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://")) && url.len() <= 2048
}
