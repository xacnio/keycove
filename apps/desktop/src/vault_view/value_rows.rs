//! The detail view of the kinds kept as named values: servers, SSH keys, wallets, API keys,
//! licences and Wi-Fi networks. One row per value, in the order of the kind's spec, plus what
//! Keycove makes of them (the command that opens a server, a wallet's words in a grid).

use keycove_i18n::{t, tr};
use super::{VaultView, code_chars, dots, row};
use crate::theme::{self, DIM, MONO, MUTE, icon, icon_button, px};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, div, rgb};
use keycove_core::SecretString;
use keycove_core::kinds::{self, Spec, Style};
use keycove_core::model::{Details, ItemKind};
use std::time::Instant;

impl VaultView {
    /// The rows of a kind with named values; the address and notes go in the second group as for
    /// every item.
    pub(super) fn value_rows(&self, kind: ItemKind, details: &Details, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        if kind == ItemKind::Server
            && let Some(command) = connection(details).command()
        {
            rows.push(self.connection_row(details, command, cx));
        }
        if kind == ItemKind::SshKey {
            let fingerprint = details.value("fingerprint");
            if !fingerprint.is_empty() {
                let shown = div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(theme::chip(details.value("key_type").to_owned(), "Key", false))
                    .child(div().font_family(MONO).text_size(px(12.5)).child(fingerprint.to_owned()));
                rows.push(row(t("Type and fingerprint"), shown, vec![self.copy_button("value-fingerprint".into(), t("Fingerprint"), cx)]));
            } else if !details.value("private_key").is_empty() {
                rows.push(row(
                    t("Type"),
                    div()
                        .text_size(px(12.5))
                        .text_color(rgb(theme::WARN))
                        .child(t("Keycove can’t read this key type yet. It’s stored in your vault but can’t be used with the SSH agent.")),
                    Vec::new(),
                ));
            }
        }
        if kind == ItemKind::Certificate {
            rows.extend(self.cert_rows(details, cx));
        }
        if kind == ItemKind::ApiKey
            && let Ok(Some(key)) = kinds::read_json_key(details.value("json"))
        {
            let mut chips = vec![theme::chip(key.kind, "Key", true).into_any_element()];
            if !key.project.is_empty() {
                chips.push(theme::chip(tr!("Project: {project}", project = key.project), "Folder", false).into_any_element());
            }
            if !key.key_id.is_empty() {
                let short: String = key.key_id.chars().take(10).collect();
                chips.push(theme::chip(tr!("Key: {short}…", short), "Key", false).into_any_element());
            }
            rows.push(row(t("JSON key"), div().flex().flex_wrap().gap(px(6.)).children(chips), Vec::new()));
        }
        let protocol = details.value("protocol");
        for spec in kinds::specs(kind) {
            if !kinds::applies(spec.key, protocol) {
                continue;
            }
            match spec.key {
                kinds::USERNAME => {
                    if let Some(username) = &details.username {
                        rows.push(self.field_row("username".into(), t(spec.label), username, false, cx));
                    }
                }
                kinds::PASSWORD => {
                    if let Some(password) = &details.password {
                        // A wallet's is a PIN, which no meter would call strong.
                        rows.push(if kind == ItemKind::Wallet {
                            self.field_row("password".into(), t(spec.label), password, true, cx)
                        } else {
                            self.password_row(t(spec.label), password, cx)
                        });
                    }
                }
                kinds::URL => {}
                key @ ("certificate" | "chain") if kind == ItemKind::Certificate => {
                    if let Some(value) = details.values.get(key).filter(|value| !value.is_empty()) {
                        rows.push(self.cert_pem_row(spec.key, t(spec.label), value.expose(), cx));
                    }
                }
                key => {
                    if let Some(value) = details.values.get(key).filter(|value| !value.is_empty()) {
                        rows.push(self.value_row(kind, spec, value, details, cx));
                    }
                }
            }
        }
        if kind == ItemKind::Wifi {
            rows.extend(self.wifi_qr_row(details, cx));
        }
        rows
    }

    fn value_row(&self, kind: ItemKind, spec: &Spec, value: &SecretString, details: &Details, cx: &mut Context<Self>) -> AnyElement {
        let key = SharedString::from(format!("value-{}", spec.key));
        match spec.style {
            Style::Choice(_) => row(t(spec.label), div().child(kinds::choice_label(spec, value.expose()).to_owned()), Vec::new()),
            Style::Text => self.field_row(key, t(spec.label), value, false, cx),
            Style::Secret => self.field_row(key, t(spec.label), value, true, cx),
            Style::Mono => {
                let shown = div().font_family(MONO).text_size(px(13.)).child(value.expose().to_owned());
                row(t(spec.label), shown, vec![self.copy_button(key, t(spec.label), cx)])
            }
            Style::Block if spec.key == "addresses" => self.lines_row(spec, value, cx),
            Style::Block => {
                let shown = div()
                    .font_family(MONO)
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .text_color(rgb(DIM))
                    .child(shortened(value.expose()));
                row(t(spec.label), shown, vec![self.copy_button(key, t(spec.label), cx)])
            }
            Style::SecretBlock => {
                // What a server or a tool reads from a file can be saved as one.
                let file = match (kind, spec.key) {
                    (ItemKind::ApiKey, "json") => Some(json_file_name(details)),
                    (ItemKind::Certificate, "private_key") => Some("privkey.pem".to_owned()),
                    _ => None,
                };
                let save = file.map(|name| self.save_button(spec.key, name, cx));
                self.secret_block_row(spec, value, save, cx)
            }
        }
    }

    /// Saves a value as a file, for the tools that want one (`gcloud`, a web server).
    pub(super) fn save_button(&self, key: &'static str, name: String, cx: &mut Context<Self>) -> AnyElement {
        icon_button(SharedString::from(format!("save-{key}")), "Download", DIM)
            .on_click(cx.listener(move |this, _, window, cx| this.save_to_file(key, name.clone(), window, cx)))
            .into_any_element()
    }

    fn save_to_file(&mut self, key: &'static str, name: String, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let path = cx.prompt_for_new_path(&super::backup_page::documents(), Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let Some(text) = this.secret_text(&format!("value-{key}")) else {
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

    pub(super) fn copy_button(&self, key: SharedString, label: &'static str, cx: &mut Context<Self>) -> AnyElement {
        icon_button(SharedString::from(format!("copy-{key}")), "Copy", DIM)
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(text) = this.secret_text(&key) {
                    this.copy(text.expose(), label, cx);
                }
            }))
            .into_any_element()
    }

    /// Wallet addresses: one a line, each copied by itself.
    fn lines_row(&self, spec: &Spec, value: &SecretString, cx: &mut Context<Self>) -> AnyElement {
        let label = t(spec.label);
        let key = spec.key;
        let lines = div().flex().flex_col().mt(px(2.)).children(value.expose().lines().enumerate().filter(|(_, line)| !line.trim().is_empty()).map(
            |(index, line)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_h(px(30.))
                    .child(div().flex_1().min_w_0().font_family(MONO).text_size(px(12.5)).child(line.trim().to_owned()))
                    .child(
                        icon_button(SharedString::from(format!("copy-value-{key}-{index}")), "Copy", DIM).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if let Some(text) = this.secret_text(&format!("value-{key}-{index}")) {
                                    this.copy(text.expose(), t("Address"), cx);
                                }
                            },
                        )),
                    )
            },
        ));
        div()
            .px(px(14.))
            .py(px(8.))
            .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(label))
            .child(lines)
            .into_any_element()
    }

    /// A private key, licence key or recovery phrase: hidden, then shown in full when asked for.
    fn secret_block_row(&self, spec: &Spec, value: &SecretString, save: Option<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let key = SharedString::from(format!("value-{}", spec.key));
        let revealed = self.revealed.as_ref().is_some_and(|(shown, _)| *shown == key);
        let words: Vec<&str> = value.expose().split_whitespace().collect();
        let seed = spec.key == "seed";
        let summary = if seed {
            tr!("{count} {count|word|words}", count = words.len())
        } else {
            let lines = value.expose().lines().count();
            if lines > 1 { tr!("{lines} {lines|line|lines}", lines) } else { String::new() }
        };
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
                .children(value.expose().lines().map(|line| code_chars(line).flex_wrap().text_size(px(12.)).text_color(rgb(DIM))))
                .into_any_element()
        };
        let label = t(spec.label);
        let reveal = icon_button(SharedString::from(format!("reveal-{key}")), if revealed { "EyeOff" } else { "Eye" }, DIM)
            .on_click(cx.listener({
                let key = key.clone();
                move |this, _, _, cx| {
                    this.revealed = if revealed { None } else { Some((key.clone(), Instant::now())) };
                    cx.notify();
                }
            }))
            .into_any_element();
        let copy = self.copy_button(key, label, cx);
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
                    .child(div().flex_1().text_size(px(11.)).text_color(rgb(MUTE)).child(label))
                    .child(reveal)
                    .children(save)
                    .child(copy),
            )
            .child(shown)
            .when(seed, |block| block.children(seed_check(&words)))
            .into_any_element()
    }

    /// The command that opens the server, to copy, and a button that runs it where Windows can.
    fn connection_row(&self, details: &Details, command: String, cx: &mut Context<Self>) -> AnyElement {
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
        actions.push(self.copy_button("connection".into(), t("Connection command"), cx));
        row(
            t("Connection"),
            div().font_family(MONO).text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(command),
            actions,
        )
    }

    /// Opens the selected server in a console (SSH, SFTP, Telnet) or Remote Desktop. The password
    /// is not passed on: the program asks for it, and it can be copied from here.
    fn open_connection(&mut self, cx: &mut Context<Self>) {
        let Some((_, details)) = self.details.as_ref() else {
            return;
        };
        let result = launch(&connection(details));
        match result {
            Ok(()) => {
                if let Some(id) = self.selected
                    && let Some(vault) = self.vault.as_mut()
                {
                    let _ = vault.edit_overview(id, |overview| overview.used_at = Some(keycove_core::now_ms()));
                }
            }
            Err(error) => self.notify_toast(error, cx),
        }
        cx.notify();
    }

    /// The values the rows above copy: `value-<key>`, one line of one (`value-addresses-2`), and
    /// the server's command.
    pub(super) fn value_text(&self, details: &Details, key: &str) -> Option<SecretString> {
        if key == "connection" {
            return connection(details).command().map(SecretString::from_string);
        }
        if key == "value-fullchain" {
            return Some(SecretString::from_string(super::cert_rows::fullchain(details)));
        }
        let key = key.strip_prefix("value-")?;
        if let Some(value) = details.values.get(key) {
            return Some(value.try_clone());
        }
        let (name, index) = key.rsplit_once('-')?;
        let index: usize = index.parse().ok()?;
        let line = details.values.get(name)?.expose().lines().filter(|line| !line.trim().is_empty()).nth(index)?;
        Some(SecretString::new(line.trim()))
    }
}

/// A long one-line value (a post-quantum public key is 1.8 KB) shown by its two ends; the copy
/// button still copies all of it.
fn shortened(text: &str) -> String {
    const LONG: usize = 400;
    const END: usize = 48;
    let length = text.chars().count();
    if length <= LONG || text.contains('\n') {
        return text.to_owned();
    }
    let start: String = text.chars().take(2 * END).collect();
    let end: String = text.chars().skip(length - END).collect();
    let size = format!("{:.1}", text.len() as f64 / 1024.).replace('.', ",");
    format!("{start} … {end}  ({size} KB)")
}

pub(super) fn connection(details: &Details) -> kinds::Connection<'_> {
    kinds::Connection {
        protocol: details.value("protocol"),
        host: details.value("host"),
        port: details.value("port").parse().ok(),
        username: details.username.as_ref().map(SecretString::expose).unwrap_or_default(),
        database: details.value("database"),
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
            .bg(rgb(theme::FIELD))
            .border_1()
            .border_color(rgb(theme::LINE))
            .child(div().w(px(18.)).text_size(px(11.)).text_color(rgb(MUTE)).child(format!("{}", index + 1)))
            .child(code_chars(word).text_size(px(13.)))
    }))
}

/// Under the grid: whether the words make a valid BIP39 phrase.
fn seed_check(words: &[&str]) -> Option<AnyElement> {
    let (text, color) = match keycove_core::kinds::check_seed(words) {
        kinds::SeedCheck::Valid => (t("Valid BIP39 recovery phrase").to_owned(), theme::SUCCESS),
        kinds::SeedCheck::NotEnglish => return None,
        kinds::SeedCheck::WordCount(count) => (tr!("{count} {count|word|words}: BIP39 phrases must have 12, 15, 18, 21, or 24 words", count), theme::WARN),
        kinds::SeedCheck::UnknownWord(index) => (tr!("Word {index} isn’t in the BIP39 list. Check the spelling", index = index + 1), theme::WARN),
        kinds::SeedCheck::Checksum => (t("All words are on the list, but the checksum doesn’t match. Check the words and their order").to_owned(), theme::WARN),
    };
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

/// `keycove-demo-0123abcd.json`, as Google names a downloaded key.
fn json_file_name(details: &Details) -> String {
    match kinds::read_json_key(details.value("json")) {
        Ok(Some(key)) if !key.project.is_empty() => {
            let id: String = key.key_id.chars().take(12).collect();
            if id.is_empty() { format!("{}.json", key.project) } else { format!("{}-{id}.json", key.project) }
        }
        _ => t("key.json").to_owned(),
    }
}
