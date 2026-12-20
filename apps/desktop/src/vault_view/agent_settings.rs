//! The SSH agent's settings: on or off, whether it got the pipe, and how to point git at it.

use keycove_i18n::{t, tr};
use super::VaultView;
use super::settings_page::section;
use crate::ssh_agent::{self, Status};
use crate::theme::{self, DANGER, DIM, MONO, MUTE, SUCCESS, WARN, icon, icon_button, toggle};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, div};
use crate::theme::rgb;
use crate::theme::px;
use std::time::Duration;

/// What to run or write once so ssh and Git use the agent.
fn setup_text() -> String {
    if cfg!(windows) {
        "git config --global core.sshCommand C:/Windows/System32/OpenSSH/ssh.exe".into()
    } else {
        // ~/.ssh/config: the first value found wins, so these lines go at the top.
        format!("Host *\n  IdentityAgent \"{}\"", ssh_agent::address().unwrap_or_default())
    }
}

impl VaultView {
    pub(super) fn render_ssh_agent(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Hidden with the SSH keys themselves.
        if keycove_core::look::kind_hidden(Some(&self.settings.hidden_nav), keycove_core::model::ItemKind::SshKey) {
            return None;
        }
        let on = self.settings.ssh_agent;
        let status = ssh_agent::status();
        let (color, text) = match (&status, on) {
            (_, false) => (MUTE, t("Off").to_owned()),
            (Status::Running, true) => (SUCCESS, tr!("Running · {pipe}", pipe = ssh_agent::address().unwrap_or_default())),
            (Status::Taken, true) if cfg!(windows) => (
                WARN,
                t("Another SSH agent is using this name, most likely the Windows “OpenSSH Authentication Agent” service. Stop it in Services, set its startup type to Disabled, then turn this setting off and back on.")
                    .to_owned(),
            ),
            (Status::Taken, true) => (
                WARN,
                t("Another program is using the agent’s socket. Close it, then turn this setting off and back on.").to_owned(),
            ),
            (Status::Failed(error), true) => (DANGER, tr!("Couldn’t start: {error}", error)),
            (Status::Off, true) => (MUTE, t("Starting…").to_owned()),
        };
        let note = |glyph: &'static str, text: &'static str| {
            div()
                .flex()
                .gap(px(8.))
                .child(div().pt(px(1.)).child(icon(glyph, DIM, 13.)))
                .child(div().flex_1().min_w_0().text_size(px(11.5)).line_height(px(16.)).text_color(rgb(DIM)).child(text))
        };
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                theme::tabbable(div().id("ssh-agent-toggle"))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .cursor_pointer()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(t("Use Keycove as your SSH agent")))
                            .child(div().text_size(px(11.)).text_color(rgb(color)).child(text)),
                    )
                    .child(toggle(on))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_setting(cx, |settings| settings.ssh_agent = !on);
                        ssh_agent::set_running(!on);
                        // The pipe is taken or not within a second or so.
                        cx.spawn(async move |this, cx| {
                            for _ in 0..3 {
                                cx.background_executor().timer(Duration::from_millis(700)).await;
                                if this.update(cx, |_, cx| cx.notify()).is_err() {
                                    return;
                                }
                            }
                        })
                        .detach();
                    })),
            )
            .child(note("Shield", t("Keys are available when the vault and protected section are unlocked. For each signature, Keycove shows you which program is requesting it and asks for approval.")))
            .child(note(
                "Terminal",
                if cfg!(windows) {
                    t("The Windows versions of ssh, scp, and sftp use Keycove automatically. Git for Windows includes its own ssh. Run this command once to use Keycove with Git:")
                } else {
                    t("Add these lines to the top of ~/.ssh/config once, so ssh, scp, sftp and Git use Keycove:")
                },
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .bg(theme::field())
                    .border_1()
                    .border_color(rgb(theme::LINE))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(MONO)
                            .text_size(px(11.5))
                            .children(setup_text().lines().map(|line| div().child(line.replace(' ', "\u{a0}")))),
                    )
                    .child(
                        icon_button("copy-git-ssh", "Copy", DIM)
                            .on_click(cx.listener(|this, _, _, cx| this.copy_public(&setup_text(), t("Command"), cx))),
                    ),
            );
        Some(section("Terminal", t("SSH agent"), t("Let ssh and Git use keys from Keycove."), body.into_any_element()))
    }
}
