//! Setting up this device from a vault the user already has on another device.
//!
//! Sign in to the sync provider (Google Drive or iCloud), find the newest sealed snapshot there,
//! then open it here with the master password and the Secret Key from the Emergency Kit. Neither
//! ever leaves this computer; the snapshot is useless without both. A backup file from Settings
//! works the same way, without the cloud.

use keycove_i18n::{t, tr};
use super::{Keycove, Phase, card};
use crate::cloud;
use crate::secure_input::SecureInput;
use crate::store;
use crate::theme::{self, accent_text, DIM, MUTE, icon, primary_button};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Window, div};
use crate::theme::rgb;
use crate::theme::px;
use gpui_component::input::{Input, InputState};
use keycove_core::Error as CoreError;
use keycove_core::vault::Vault;
use keycove_crypto::AccountSecretKey;
use keycove_drive::{AuthError, Connect};
use keycove_sync::{Provider, Store};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The vaults to set this device up from: every vault in the account (newest first) that no
/// profile here holds yet, or a backup file. With more than one, the user picks one; it is tried
/// first and the others after it, so the first the typed credentials open is used, as on the phones.
pub(super) struct Found {
    /// Each vault's newest copy, and whether it is protected by a Secret Key as well.
    candidates: Vec<Candidate>,
    /// The picked one, an index into `candidates` (the newest until the user picks another).
    chosen: usize,
}

pub(super) struct Candidate {
    needs_secret_key: bool,
    snapshot: Vec<u8>,
    /// How many devices sync it; 0 for a backup file.
    devices: usize,
    /// Its profile's name, masked ("K•••••l"); `None` without a label file.
    label: Option<String>,
    /// Its profile's colour (0xRRGGBB).
    color: Option<u32>,
    /// When its newest copy was uploaded (ms since the Unix epoch); `None` for a backup file.
    synced_at: Option<i64>,
}

impl Candidate {
    /// A backup file.
    fn of(snapshot: Vec<u8>) -> Candidate {
        Candidate {
            needs_secret_key: keycove_core::vault::sync::snapshot_needs_secret_key(&snapshot).unwrap_or(true),
            snapshot,
            devices: 0,
            label: None,
            color: None,
            synced_at: None,
        }
    }

    /// A vault in the synced account.
    fn synced(found: keycove_sync::engine::Found) -> Candidate {
        Candidate {
            needs_secret_key: found.needs_secret_key,
            synced_at: rfc3339_ms(&found.modified),
            snapshot: found.snapshot,
            devices: found.devices,
            label: found.label,
            color: found.color,
        }
    }
}

impl Found {
    fn new(candidates: Vec<Candidate>) -> Found {
        Found { candidates, chosen: 0 }
    }

    fn chosen(&self) -> &Candidate {
        &self.candidates[self.chosen]
    }

    /// Whether any of the vaults takes a Secret Key (the field exists then; it is shown while the
    /// picked one takes it).
    fn any_needs_secret_key(&self) -> bool {
        self.candidates.iter().any(|candidate| candidate.needs_secret_key)
    }

    /// The order the credentials are tried in: the picked vault, then the others, newest first.
    fn order(&self) -> impl Iterator<Item = &Candidate> {
        std::iter::once(self.chosen())
            .chain(self.candidates.iter().enumerate().filter(|(index, _)| *index != self.chosen).map(|(_, candidate)| candidate))
    }
}

/// A UTC RFC 3339 time (`2026-12-18T03:21:56.599Z`, or with an offset) as ms since the Unix epoch.
fn rfc3339_ms(text: &str) -> Option<i64> {
    let text = text.trim();
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    if text.get(4..5)? != "-" || text.get(7..8)? != "-" || !matches!(text.get(10..11)?, "T" | "t" | " ") {
        return None;
    }
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let mut rest = text.get(19..)?;
    let mut ms = 0;
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = fraction.chars().take_while(char::is_ascii_digit).count();
        ms = format!("{:0<3}", &fraction[..digits.min(3)]).parse().ok()?;
        rest = &fraction[digits..];
    }
    let offset = match rest {
        "Z" | "z" | "" => 0,
        _ => {
            let sign = match rest.get(..1)? {
                "+" => 1,
                "-" => -1,
                _ => return None,
            };
            let (hours, minutes) = rest.get(1..)?.split_once(':')?;
            sign * (hours.parse::<i64>().ok()? * 60 + minutes.parse::<i64>().ok()?)
        }
    };
    // Days since 1970-01-01 (Howard Hinnant's days_from_civil).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    Some((((days * 24 + hour) * 60 + minute - offset) * 60 + second) * 1000 + ms)
}

// Lives once, briefly, on the setup screen.
#[allow(clippy::large_enum_variant)]
pub(super) enum Stage {
    /// Waiting for the user to start (or finish) the sign-in.
    SignIn { cancel: Option<Arc<AtomicBool>> },
    Found {
        /// `None` when restoring from a backup file.
        remote: Option<Box<dyn Store>>,
        found: Found,
        /// The synced account, or the backup file's name.
        origin: String,
        password: Entity<SecureInput>,
        /// Shown only for a two-secret vault; a password-only vault has none.
        secret_key: Option<Entity<InputState>>,
    },
}

impl Keycove {
    pub(super) fn show_join(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self._subscriptions.clear();
        self.error = None;
        self.phase = Phase::Join(Stage::SignIn { cancel: None });
        cx.notify();
    }

    fn join_sign_in(&mut self, provider: Provider, window: &mut Window, cx: &mut Context<Self>) {
        let Phase::Join(Stage::SignIn { cancel }) = &mut self.phase else {
            return;
        };
        if cancel.is_some() {
            return;
        }
        let flag = Arc::new(AtomicBool::new(false));
        *cancel = Some(flag.clone());
        self.error = None;
        cx.notify();
        let (url_sender, url) = futures::channel::oneshot::channel::<String>();
        // The vaults this device's other profiles already have are not offered again.
        let siblings = store::sibling_vaults();
        let work = cx.background_executor().spawn(async move {
            // `Err(None)`: cancelled, nothing to say.
            type Outcome = Result<(Box<dyn Store>, Option<Found>), Option<String>>;
            let mut remote = provider
                .sign_in(
                    move |url| {
                        let _ = url_sender.send(url);
                    },
                    &flag,
                )
                .map_err(|error| match error {
                    AuthError::Cancelled => None,
                    other => Some(other.to_string()),
                })?;
            // Every vault in the account no profile here holds yet, the most recently synced first:
            // the credentials typed next pick the one they open.
            let found: Vec<_> = keycove_sync::engine::find_vaults(remote.as_mut())
                .map_err(|error| Some(error.to_string()))?
                .into_iter()
                .filter(|found| !siblings.contains(&found.vault))
                .collect();
            let found = (!found.is_empty()).then(|| Found::new(found.into_iter().map(Candidate::synced).collect()));
            Outcome::Ok((remote, found))
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(url) = url.await {
                let _ = this.update(cx, |_, cx| cx.open_url(&url));
            }
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !matches!(this.phase, Phase::Join(Stage::SignIn { .. })) {
                    return;
                }
                this.phase = Phase::Join(Stage::SignIn { cancel: None });
                match result {
                    Ok((remote, Some(found))) => {
                        let origin = cloud::label(provider, &remote.account());
                        this.show_found(Some(remote), found, origin, window, cx);
                    }
                    Ok((remote, None)) => {
                        this.error = Some(
                            tr!(
                                "No Keycove vault found in {account}. On your other device, go to Settings › Sync and connect to {provider} first.",
                                account = cloud::label(provider, &remote.account()),
                                provider = provider.name()
                            )
                            .into(),
                        );
                    }
                    Err(None) => {}
                    Err(Some(error)) => this.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn show_found(
        &mut self,
        remote: Option<Box<dyn Store>>,
        found: Found,
        origin: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self._subscriptions.clear();
        let password = self.password_field(t("Master password"), window, cx, Self::join);
        // Made when any of the vaults takes a key; shown (and focused first) while the picked one does.
        let secret_key = found
            .any_needs_secret_key()
            .then(|| cx.new(|cx| InputState::new(window, cx).placeholder(t("Secret Key: K1-XXXX-XXXX-…"))));
        match &secret_key {
            Some(field) if found.chosen().needs_secret_key => field.update(cx, |field, cx| field.focus(window, cx)),
            _ => password.read(cx).focus(window),
        }
        self.error = None;
        self.phase = Phase::Join(Stage::Found {
            remote,
            found,
            origin,
            password,
            secret_key,
        });
        cx.notify();
    }

    fn restore_from_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Restore").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let read = std::fs::read(&path).map_err(|error| error.to_string()).and_then(|bytes| {
                keycove_core::vault::sync::peek(&bytes)
                    .map(|_| bytes)
                    .map_err(|_| t("This isn’t a Keycove backup.").to_owned())
            });
            let _ = this.update_in(cx, |this, window, cx| {
                match read {
                    Ok(snapshot) => {
                        let name = path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let found = Found::new(vec![Candidate::of(snapshot)]);
                        this.show_found(None, found, name, window, cx);
                    }
                    Err(error) => this.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Picks the vault tried first.
    fn choose_join_vault(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Phase::Join(Stage::Found {
            found,
            password,
            secret_key,
            ..
        }) = &mut self.phase
        else {
            return;
        };
        if index >= found.candidates.len() || found.chosen == index {
            return;
        }
        found.chosen = index;
        match secret_key {
            Some(field) if found.chosen().needs_secret_key && field.read(cx).value().trim().is_empty() => {
                field.update(cx, |field, cx| field.focus(window, cx));
            }
            _ => password.read(cx).focus(window),
        }
        self.error = None;
        cx.notify();
    }

    fn cancel_join_sign_in(&mut self, cx: &mut Context<Self>) {
        if let Phase::Join(Stage::SignIn { cancel }) = &mut self.phase
            && let Some(flag) = cancel.take()
        {
            flag.store(true, Ordering::Relaxed);
        }
        cx.notify();
    }

    fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Phase::Join(Stage::Found {
            remote,
            found,
            password,
            secret_key,
            ..
        }) = &mut self.phase
        else {
            return;
        };
        if password.read(cx).is_empty() {
            return;
        }
        // The picked vault decides: a two-secret one needs a key that parses. For a password-only
        // one the field is hidden; a key typed there earlier still lets the others be tried as well.
        let typed_key = secret_key.as_ref().map(|field| field.read(cx).value());
        let key = match typed_key.map(|typed| AccountSecretKey::parse(&typed)) {
            Some(Ok(key)) => Some(key),
            _ if found.chosen().needs_secret_key => {
                self.error = Some(t("Invalid Secret Key. Enter it exactly as shown in your Emergency Kit.").into());
                cx.notify();
                return;
            }
            _ => None,
        };
        let remote = remote.take();
        let candidates: Vec<(bool, Vec<u8>)> =
            found.order().map(|candidate| (candidate.needs_secret_key, candidate.snapshot.clone())).collect();
        let typed = password.update(cx, |field, _| field.take_typed());
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let (result, key) = cx
                .background_executor()
                .spawn(async move {
                    // The picked vault, then the others: the first these credentials open; wrong for
                    // all of them: wrong credentials.
                    let result = typed
                        .attempt(|password| {
                            let mut result = Err(CoreError::WrongCredentials);
                            for (needs_key, snapshot) in &candidates {
                                let key = match (needs_key, key.as_ref()) {
                                    (true, None) => continue,
                                    (true, Some(key)) => Some(key),
                                    (false, _) => None,
                                };
                                result = Vault::join_opt(&store::vault_path(), snapshot, password, key);
                                if !matches!(result, Err(CoreError::WrongCredentials)) {
                                    break;
                                }
                            }
                            result
                        })
                        .map(|(mut vault, old_reading)| {
                            // Made with the old reading of the keys: the typed password from now on.
                            if old_reading {
                                let _ = vault.change_password_opt(&typed.text, key.as_ref());
                            }
                            vault
                        });
                    (result, key)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(vault) => {
                        if let Some(key) = &key {
                            let _ = store::save_secret_key(key);
                        }
                        if let Some(remote) = &remote
                            && let Err(error) = cloud::save(&store::profile_dir(), remote.as_ref())
                        {
                            this.error = Some(tr!("Couldn’t save session: {error}", error).into());
                        }
                        this.open(vault, window, cx);
                    }
                    Err(error) => {
                        if let Phase::Join(Stage::Found { remote: slot, password, .. }) = &mut this.phase {
                            *slot = remote;
                            password.update(cx, |field, cx| {
                                field.invalid = true;
                                cx.notify();
                            });
                            password.read(cx).focus(window);
                        }
                        this.error = Some(match error {
                            CoreError::WrongCredentials => t("Incorrect master password or Secret Key.").into(),
                            CoreError::AlreadyExists => t("There’s already a vault on this computer.").into(),
                            other => tr!("Couldn’t set up the vault: {other}", other).into(),
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn leave_join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_join_sign_in(cx);
        self.error = None;
        self.show_setup(window, cx);
        cx.notify();
    }

    pub(super) fn render_join(&self, stage: &Stage, cx: &mut Context<Self>) -> AnyElement {
        let back = theme::secondary_button("join-back")
            .w_full()
            .h(px(38.))
            .justify_center()
            .child(t("Back"))
            .on_click(cx.listener(|this, _, window, cx| this.leave_join(window, cx)));
        match stage {
            Stage::SignIn { cancel } => {
                let waiting = cancel.is_some();
                let restore = theme::secondary_button("join-file")
                    .w_full()
                    .h(px(38.))
                    .justify_center()
                    .child(icon("File", DIM, 13.))
                    .child(t("Restore from a backup file"))
                    .on_click(cx.listener(|this, _, window, cx| this.restore_from_file(window, cx)));
                card(
                    t("Connect to your existing vault"),
                    t("If you turned on sync under Settings › Sync on your other device, an encrypted copy of your vault is in your Google Drive or iCloud. Sign in to it or choose your backup file. You’ll need your master password and Secret Key to open the vault here."),
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .children(self.error_line())
                        .child(if waiting {
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(DIM))
                                        .text_center()
                                        .child(t("Choose your account in the browser, grant access, then return here…")),
                                )
                                .child(
                                    theme::secondary_button("join-cancel")
                                        .w_full()
                                        .h(px(38.))
                                        .justify_center()
                                        .child(t("Cancel sign-in"))
                                        .on_click(cx.listener(|this, _, _, cx| this.cancel_join_sign_in(cx))),
                                )
                                .into_any_element()
                        } else if !Provider::ALL.into_iter().any(Provider::configured) {
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(MUTE))
                                .child(t("Cloud sync isn’t configured in this build of Keycove."))
                                .into_any_element()
                        } else {
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.))
                                .children(Provider::ALL.into_iter().filter(|provider| provider.configured()).map(|provider| {
                                    let label = match provider {
                                        Provider::Google => t("Sign in with Google"),
                                        Provider::ICloud => t("Sign in with iCloud"),
                                    };
                                    primary_button(SharedString::from(format!("join-{}", provider.id())), label)
                                        .w_full()
                                        .on_click(cx.listener(move |this, _, window, cx| this.join_sign_in(provider, window, cx)))
                                }))
                                .into_any_element()
                        })
                        .when(!waiting, |column| column.child(restore))
                        .child(back),
                )
            }
            Stage::Found {
                found,
                origin,
                password,
                secret_key,
                remote,
            } => {
                let (glyph, detail) = match (remote, found.chosen().devices, found.candidates.len()) {
                    (None, ..) => ("File", t("Encrypted backup file").to_owned()),
                    (Some(_), _, vaults) if vaults > 1 => {
                        ("Cloud", tr!("{count} vaults in this account; the one your password opens is used", count = vaults))
                    }
                    (Some(_), count, _) => ("Cloud", tr!("Vault syncing on {count} {count|device|devices}", count)),
                };
                let key_shown = secret_key.is_some() && found.chosen().needs_secret_key;
                let subtitle = if key_shown {
                    t("Enter the Secret Key from your Emergency Kit and your master password to open your vault on this device.")
                } else {
                    t("Enter your master password to open your vault on this device.")
                };
                card(
                    t("Vault found"),
                    subtitle,
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(
                            div()
                                .p(px(12.))
                                .rounded(px(8.))
                                .bg(rgb(theme::PANEL))
                                .border_1()
                                .border_color(rgb(theme::LINE))
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(icon(glyph, accent_text(), 16.))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            theme::one_line(origin.clone())
                                                .text_size(px(12.5))
                                                .font_weight(FontWeight::MEDIUM),
                                        )
                                        .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(detail)),
                                ),
                        )
                        .when(found.candidates.len() > 1, |column| column.child(self.render_join_picker(found, cx)))
                        .children(
                            secret_key
                                .as_ref()
                                .filter(|_| key_shown)
                                .map(|field| Input::new(field).h(px(38.)).font_family(theme::MONO)),
                        )
                        .child(div().w_full().flex().child(password.clone()))
                        .children(self.error_line())
                        .child(
                            primary_button("join-open", if self.busy { t("Unlocking…") } else { t("Open on this device") })
                                .w_full()
                                .on_click(cx.listener(|this, _, window, cx| this.join(window, cx))),
                        )
                        .child(back),
                )
            }
        }
    }

    /// The vaults of the account to pick from, when it holds more than one.
    fn render_join_picker(&self, found: &Found, cx: &mut Context<Self>) -> AnyElement {
        let rows = found.candidates.iter().enumerate().map(|(index, candidate)| {
            let on = index == found.chosen;
            let detail = match candidate.synced_at {
                Some(at) => tr!(
                    "synced {time} · {count} {count|device|devices}",
                    time = crate::vault_view::relative_time(at).to_lowercase(),
                    count = candidate.devices
                ),
                None => tr!("Vault syncing on {count} {count|device|devices}", count = candidate.devices),
            };
            let label = candidate.label.clone().unwrap_or_else(|| t("Unnamed vault").to_owned());
            theme::tabbable(
                div()
                    .id(SharedString::from(format!("join-vault-{index}")))
                    .w_full()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .border_1()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .cursor_pointer()
                    .active(|style| style.bg(theme::pressed()))
                    .when(on, |row| row.bg(theme::selected()).border_color(rgb(theme::LINE_STRONG)))
                    .when(!on, |row| row.border_color(rgb(theme::LINE)).hover(|style| style.bg(theme::hover())))
                    .child(match candidate.color {
                        Some(color) => crate::profile_switcher::dot(color, 10.),
                        None => div().size(px(10.)).flex_shrink_0().rounded_full().border_1().border_color(rgb(theme::LINE_STRONG)),
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                theme::one_line(label)
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(if candidate.label.is_some() { theme::TEXT } else { DIM })),
                            )
                            .child(theme::one_line(detail).text_size(px(11.)).text_color(rgb(MUTE))),
                    )
                    .when(candidate.needs_secret_key, |row| {
                        row.child(
                            div()
                                .flex_shrink_0()
                                .px(px(6.))
                                .py(px(1.))
                                .rounded(px(5.))
                                .bg(theme::raised())
                                .border_1()
                                .border_color(rgb(theme::LINE))
                                .text_size(px(10.5))
                                .text_color(rgb(DIM))
                                .child(t("Secret Key")),
                        )
                    })
                    .on_click(cx.listener(move |this, _, window, cx| this.choose_join_vault(index, window, cx))),
            )
        });
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(t("Which vault?")))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(MUTE))
                            .child(t("This account holds more than one vault. Names are shown masked.")),
                    ),
            )
            .child(
                div()
                    .id("join-vaults")
                    .w_full()
                    .max_h(px(220.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .children(rows),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::rfc3339_ms;

    #[test]
    fn reads_rfc3339() {
        assert_eq!(rfc3339_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(rfc3339_ms("2026-12-18T03:21:56.599Z"), Some(1_797_564_116_599));
        assert_eq!(rfc3339_ms("2000-02-29T00:00:00.000Z"), Some(951_782_400_000));
        assert_eq!(rfc3339_ms("2000-02-29T03:00:00+03:00"), Some(951_782_400_000));
        assert_eq!(rfc3339_ms("2026-12-18T03:21:56.5Z"), Some(1_797_564_116_500));
        assert_eq!(rfc3339_ms(""), None);
        assert_eq!(rfc3339_ms("yesterday"), None);
    }
}
