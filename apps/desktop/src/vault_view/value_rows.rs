//! The rows of an item's own values (`keycove_core::detail::rows`) as the desktop draws them:
//! the command that opens a server, a wallet's words in a grid, a Wi-Fi network's QR code, a
//! certificate's state. What a row holds and how it is copied, opened or saved comes from the core.

use keycove_i18n::{t, tr};
use super::{VaultView, code_chars, dots, row};
use crate::theme::{self, DIM, MONO, MUTE, icon, icon_button, px};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, div};
use crate::theme::rgb;
use keycove_core::detail::{self, Row};
use keycove_core::kinds;
use keycove_core::model::{Details, ItemKind};
use std::time::Instant;

impl VaultView {
    /// One row of the item's own values (`keycove_core::detail::rows`, panel `values`) as the
    /// desktop draws it. A card's values are on the card's picture instead.
    pub(super) fn value_row(&self, kind: ItemKind, item: &Row, details: &Details, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let key = item.key.as_str();
        let label = item.label.as_str();
        let one = |element: AnyElement| vec![element];
        match key {
            _ if key.starts_with("card.") => Vec::new(),
            // A wallet's is a PIN, which no meter would call strong.
            "password" if kind != ItemKind::Wallet => one(self.password_row(item, cx)),
            "connection" => one(self.connection_row(details, item, cx)),
            "value.fingerprint" => {
                let shown = div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(theme::chip(details.value("key_type").to_owned(), "Key", false))
                    .child(div().font_family(MONO).text_size(px(12.5)).child(item.value.clone()));
                one(row(label, shown, vec![self.copy_button(item, t("Fingerprint"), cx)]))
            }
            "key_type" | "cert.status" => one(row(label, div().text_size(px(12.5)).text_color(rgb(theme::WARN)).child(item.value.clone()), Vec::new())),
            // The certificate's state heads its names.
            "cert.names" => self.cert_status_row(details).into_iter().chain([self.lines_row(item, t("Domain"), cx)]).collect(),
            "json_key" => {
                let mut parts = item.value.split(" · ");
                let chips = parts
                    .next()
                    .map(|kind| theme::chip(kind.to_owned(), "Key", true).into_any_element())
                    .into_iter()
                    .chain(parts.map(|part| theme::chip(part.to_owned(), "Folder", false).into_any_element()));
                one(row(label, div().flex().flex_wrap().gap(px(6.)).children(chips), Vec::new()))
            }
            "wifi_qr" => one(self.wifi_qr_row(&item.value, cx)),
            _ => one(match item.style {
                "choice" => row(label, div().child(item.display.clone()), Vec::new()),
                "mono" => {
                    let shown = div().font_family(MONO).text_size(px(13.)).child(item.display.clone());
                    row(label, shown, if item.copyable { vec![self.copy_button(item, label, cx)] } else { Vec::new() })
                }
                "lines" => self.lines_row(item, t("Address"), cx),
                "multiline" if key.starts_with("value.") => {
                    let shown = div().font_family(MONO).text_size(px(12.)).line_height(px(18.)).text_color(rgb(DIM)).child(item.display.clone());
                    row(label, shown, vec![self.copy_button(item, label, cx)])
                }
                "secret_block" => self.secret_block_row(item, cx),
                "pem" => self.cert_pem_row(item, cx),
                _ if !item.copyable => row(label, div().child(item.display.clone()), Vec::new()),
                _ => self.field_row(item, cx),
            }),
        }
    }

    /// Saves a value as a file, for the tools that want one (`gcloud`, a web server), under the
    /// name `keycove_core::detail` gives it. `key` is what [`VaultView::secret_text`] reads.
    pub(super) fn save_button(&self, key: &str, name: String, cx: &mut Context<Self>) -> AnyElement {
        let key = key.to_owned();
        icon_button(SharedString::from(format!("save-{key}")), "Download", DIM)
            .on_click(cx.listener(move |this, _, window, cx| this.save_to_file(key.clone(), name.clone(), window, cx)))
            .into_any_element()
    }

    fn save_to_file(&mut self, key: String, name: String, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let path = cx.prompt_for_new_path(&super::backup_page::documents(), Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let Some(text) = this.secret_text(&key) else {
                    return;
                };
                match crate::store::write_private(&path, text.expose().as_bytes()) {
                    Ok(()) => this.notify_toast(t("Saved an unencrypted copy to a file · Delete it when you’re done"), cx),
                    Err(error) => this.notify_toast(tr!("Couldn’t save: {error}", error), cx),
                }
            });
        })
        .detach();
    }

    /// Copies the row's value, read again at click time.
    pub(super) fn copy_button(&self, item: &Row, what: &str, cx: &mut Context<Self>) -> AnyElement {
        let key = item.key.clone();
        let what = what.to_owned();
        icon_button(SharedString::from(format!("copy-{key}")), "Copy", DIM)
            .on_click(cx.listener(move |this, _, _, cx| this.copy_value(&key, &what, cx)))
            .into_any_element()
    }

    /// Wallet addresses, a certificate's names: one a line, each copied by itself (as `what`).
    fn lines_row(&self, item: &Row, what: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let key = item.key.clone();
        let lines = div().flex().flex_col().mt(px(2.)).children(item.value.lines().filter(|line| !line.trim().is_empty()).enumerate().map(
            |(index, line)| {
                let key = format!("{key}#{index}");
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_h(px(30.))
                    .child(div().flex_1().min_w_0().font_family(MONO).text_size(px(12.5)).child(line.trim().to_owned()))
                    .child(
                        icon_button(SharedString::from(format!("copy-{key}")), "Copy", DIM)
                            .on_click(cx.listener(move |this, _, _, cx| this.copy_value(&key, what, cx))),
                    )
            },
        ));
        div()
            .px(px(14.))
            .py(px(8.))
            .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(item.label.clone()))
            .child(lines)
            .into_any_element()
    }

    /// A private key, licence key or recovery phrase: hidden, then shown in full when asked for.
    /// What a tool reads from a file has a button that saves it as one (`Row::save_as`).
    fn secret_block_row(&self, item: &Row, cx: &mut Context<Self>) -> AnyElement {
        let key = SharedString::from(item.key.clone());
        let revealed = self.revealed.as_ref().is_some_and(|(shown, _)| *shown == key);
        let words: Vec<&str> = item.value.split_whitespace().collect();
        let seed = item.key == "value.seed";
        // How many words or lines, from the row.
        let summary = item.display.clone();
        let save = item.save_as.clone().map(|name| self.save_button(&item.key, name, cx));
        let shown = if !revealed {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(dots(8))
                .when(!summary.is_empty(), |line| line.child(div().text_size(px(11.5)).text_color(rgb(MUTE)).child(summary.clone())))
                .into_any_element()
        } else if seed {
            seed_grid(&words).into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .mt(px(2.))
                .children(item.value.lines().map(|line| code_chars(line).flex_wrap().text_size(px(12.)).text_color(rgb(DIM))))
                .into_any_element()
        };
        let label = item.label.as_str();
        let reveal = icon_button(SharedString::from(format!("reveal-{key}")), if revealed { "EyeOff" } else { "Eye" }, DIM)
            .on_click(cx.listener({
                let key = key.clone();
                move |this, _, _, cx| {
                    this.revealed = if revealed { None } else { Some((key.clone(), Instant::now())) };
                    cx.notify();
                }
            }))
            .into_any_element();
        let copy = self.copy_button(item, label, cx);
        if !revealed {
            return row(label, shown, [Some(reveal), save, Some(copy)].into_iter().flatten().collect());
        }
        // Open, the buttons head the block instead of sitting beside its middle.
        div()
            .px(px(14.))
            .py(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(div().flex_1().text_size(px(11.)).text_color(rgb(MUTE)).child(item.label.clone()))
                    .child(reveal)
                    .children(save)
                    .child(copy),
            )
            .child(shown)
            .when(seed, |block| block.children(seed_check(&words)))
            .into_any_element()
    }

    /// The command that opens the server, to copy, and a button that runs it where Windows can.
    fn connection_row(&self, details: &Details, item: &Row, cx: &mut Context<Self>) -> AnyElement {
        let mut actions = Vec::new();
        if can_open(details.value("protocol")) {
            actions.push(
                theme::secondary_button("connect")
                    .h(px(28.))
                    .child(icon("ExternalLink", DIM, 13.))
                    .child(t("Connect"))
                    .on_click(cx.listener(|this, _, _, cx| this.open_connection(cx)))
                    .into_any_element(),
            );
        }
        actions.push(self.copy_button(item, t("Connection command"), cx));
        row(&item.label, div().font_family(MONO).text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(item.value.clone()), actions)
    }

    /// Opens the selected server in a console (SSH, SFTP, Telnet) or Remote Desktop. The password
    /// is not passed on: the program asks for it, and it can be copied from here.
    fn open_connection(&mut self, cx: &mut Context<Self>) {
        let Some((_, details)) = self.details.as_ref() else {
            return;
        };
        let result = launch(&detail::connection(details));
        match result {
            Ok(()) => {
                if let Some(id) = self.selected
                    && let Some(vault) = self.vault.as_mut()
                {
                    let _ = vault.record_use(id);
                }
            }
            Err(error) => self.notify_toast(error, cx),
        }
        cx.notify();
    }
}

fn can_open(protocol: &str) -> bool {
    cfg!(windows) && matches!(protocol, "ssh" | "sftp" | "telnet" | "rdp")
}

/// Only what a host name, address or user name can hold reaches the command line.
fn plain(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('-')
        && text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']' | '%'))
}

fn launch(connection: &kinds::Connection) -> Result<(), String> {
    if !plain(connection.host) {
        return Err(t("The server address contains unexpected characters").into());
    }
    if !connection.username.is_empty() && !plain(connection.username) {
        return Err(t("The username contains unexpected characters. Copy and run the command manually").into());
    }
    let target = if connection.username.is_empty() {
        connection.host.to_owned()
    } else {
        format!("{}@{}", connection.username, connection.host)
    };
    let port = connection.port.map(|port| port.to_string());
    let (program, args): (&str, Vec<String>) = match connection.protocol {
        "ssh" => ("ssh", port.map(|port| vec!["-p".into(), port]).unwrap_or_default().into_iter().chain([target]).collect()),
        "sftp" => ("sftp", port.map(|port| vec!["-P".into(), port]).unwrap_or_default().into_iter().chain([target]).collect()),
        "telnet" => ("telnet", [connection.host.to_owned()].into_iter().chain(port).collect()),
        "rdp" => {
            let host = match connection.port {
                Some(port) => format!("{}:{port}", connection.host),
                None => connection.host.to_owned(),
            };
            ("mstsc", vec![format!("/v:{host}")])
        }
        _ => return Err(t("Copy and run the command for this protocol").into()),
    };
    spawn_console(program, &args).map_err(|_| tr!("{program} not found. You can install it from Windows optional features", program))
}

#[cfg(windows)]
fn spawn_console(program: &str, args: &[String]) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    std::process::Command::new(program).args(args).creation_flags(CREATE_NEW_CONSOLE).spawn().map(|_| ())
}

#[cfg(not(windows))]
fn spawn_console(_: &str, _: &[String]) -> std::io::Result<()> {
    Err(std::io::Error::other("unsupported"))
}

/// A recovery phrase as the wallet showed it: numbered, in columns.
fn seed_grid(words: &[&str]) -> impl IntoElement {
    div().flex().flex_wrap().gap(px(6.)).mt(px(6.)).children(words.iter().enumerate().map(|(index, word)| {
        div()
            .w(px(132.))
            .h(px(30.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(6.))
            .bg(theme::field())
            .border_1()
            .border_color(rgb(theme::LINE))
            .child(div().w(px(18.)).text_size(px(11.)).text_color(rgb(MUTE)).child(format!("{}", index + 1)))
            .child(code_chars(word).text_size(px(13.)))
    }))
}

/// Under the grid: whether the words make a valid BIP39 phrase.
fn seed_check(words: &[&str]) -> Option<AnyElement> {
    // The words every app shows (`SeedCheck::message`).
    let check = keycove_core::kinds::check_seed(words);
    let text = check.message()?;
    let color = if check == kinds::SeedCheck::Valid { theme::SUCCESS } else { theme::WARN };
    Some(
        div()
            .mt(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(11.5))
            .text_color(rgb(color))
            .child(icon(if color == theme::SUCCESS { "Check" } else { "Shield" }, color, 13.))
            .child(text)
            .into_any_element(),
    )
}
