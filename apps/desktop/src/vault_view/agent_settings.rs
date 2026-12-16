//! The SSH agent's settings: on or off, whether it got the pipe, and how to point git at it.

use super::VaultView;
use super::settings_page::section;
use crate::ssh_agent::{self, Status};
use crate::theme::{self, DANGER, DIM, MONO, MUTE, SUCCESS, WARN, icon, icon_button, toggle};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, div, rgb};
use crate::theme::px;
use std::time::Duration;

const GIT_COMMAND: &str = "git config --global core.sshCommand C:/Windows/System32/OpenSSH/ssh.exe";

impl VaultView {
    pub(super) fn render_ssh_agent(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Hidden with the SSH keys themselves.
        if self.settings.hidden_nav.iter().any(|id| id == crate::item_kinds::id(keycove_core::model::ItemKind::SshKey)) {
            return None;
        }
        let on = self.settings.ssh_agent;
        let status = ssh_agent::status();
        let (color, text) = match (&status, on) {
            (_, false) => (MUTE, "Kapalı".to_owned()),
            (Status::Running, true) => (SUCCESS, format!("Çalışıyor · {}", ssh_agent::PIPE)),
            (Status::Taken, true) => (
                WARN,
                "Bu adı başka bir SSH agent tutuyor, büyük ihtimalle Windows'un \"OpenSSH Authentication Agent\" hizmeti. \
                 Hizmetler'den onu durdurup başlangıç türünü Devre dışı yap, sonra burayı kapatıp aç."
                    .to_owned(),
            ),
            (Status::Failed(error), true) => (DANGER, format!("Başlatılamadı: {error}")),
            (Status::Off, true) => (MUTE, "Başlıyor…".to_owned()),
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
                            .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child("Keycove'u SSH agent olarak kullan"))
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
            .child(note("Shield", "Anahtarlar kasa (ve korumalı bölüm) açıkken verilir. Her imza için hangi programın istediği gösterilir ve onayın sorulur."))
            .child(note("Terminal", "Windows'un kendi ssh, scp ve sftp komutları bunu kendiliğinden kullanır. Git for Windows kendi ssh'ını getirir; Keycove'u kullanması için bir kez şunu çalıştır:"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .bg(rgb(theme::FIELD))
                    .border_1()
                    .border_color(rgb(theme::LINE))
                    .child(div().flex_1().min_w_0().font_family(MONO).text_size(px(11.5)).child(GIT_COMMAND))
                    .child(
                        icon_button("copy-git-ssh", "Copy", DIM)
                            .on_click(cx.listener(|this, _, _, cx| this.copy(GIT_COMMAND, "Komut", cx))),
                    ),
            );
        Some(section("Terminal", "SSH agent", "ssh ve git, anahtarları Keycove'dan alsın.", body.into_any_element()))
    }
}
