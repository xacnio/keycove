// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! First-run steps after a vault is created or joined: sync, autofill, done. The vault is open
//! behind them; every step can be skipped and "Skip setup" goes straight in. The step bar is
//! shared with the setup cards (`app.rs`), which are step one.

use keycove_i18n::{t, tr};
use super::VaultView;
use crate::theme::{self, accent_text, DIM, MUTE, ON_ACCENT, TEXT, icon, primary_button, well};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, div};
use crate::theme::rgb;
use crate::theme::px;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Step {
    Sync,
    Autofill,
    Done,
}

impl Step {
    /// In the step bar; 0 is the vault itself.
    fn index(self) -> usize {
        match self {
            Self::Sync => 1,
            Self::Autofill => 2,
            Self::Done => 3,
        }
    }

    fn next(self) -> Option<Self> {
        match self {
            Self::Sync => Some(Self::Autofill),
            Self::Autofill => Some(Self::Done),
            Self::Done => None,
        }
    }

    fn back(self) -> Option<Self> {
        match self {
            Self::Sync => None,
            Self::Autofill => Some(Self::Sync),
            Self::Done => Some(Self::Autofill),
        }
    }
}

const WIDTH: f32 = 580.;

fn column(content: impl IntoElement) -> gpui::Div {
    div().w_full().max_w(px(WIDTH)).child(content)
}

/// System Settings › General › AutoFill & Passwords.
#[cfg(target_os = "macos")]
const AUTOFILL_SETTINGS: &str = "x-apple.systempreferences:com.apple.Passwords-Settings.extension";

/// Step bar: vault, sync, autofill, done. `current` counts from 0.
pub(crate) fn progress(current: usize) -> AnyElement {
    let labels = [t("Vault"), t("Sync"), t("Autofill"), t("Done")];
    let total = labels.len();
    let mut row = div().flex().items_center().gap(px(8.));
    for (index, label) in labels.into_iter().enumerate() {
        let done = index < current;
        let on = index == current;
        let dot = div()
            .size(px(20.))
            .flex_shrink_0()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .border_1()
            .when(done, |dot| dot.bg(theme::accent_fill()).border_color(theme::alpha(theme::accent(), 0.)).child(icon("Check", ON_ACCENT, 11.)))
            .when(on, |dot| dot.border_color(rgb(accent_text())).text_color(rgb(accent_text())).child((index + 1).to_string()))
            .when(!done && !on, |dot| dot.border_color(rgb(theme::LINE_STRONG)).text_color(rgb(MUTE)).child((index + 1).to_string()));
        if index > 0 {
            row = row.child(div().w(px(22.)).h(px(1.)).bg(rgb(if done || on { accent_text() } else { theme::LINE_STRONG })));
        }
        row = row.child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(dot)
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                        .text_color(rgb(if on { TEXT } else if done { DIM } else { MUTE }))
                        .child(label),
                ),
        );
    }
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .child(row)
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(MUTE))
                .child(tr!("Step {step} of {total}", step = current.min(total - 1) + 1, total)),
        )
        .into_any_element()
}

impl VaultView {
    /// After setup or joining: the remaining first-run steps.
    pub fn start_onboarding(&mut self, cx: &mut Context<Self>) {
        self.onboarding = Some(Step::Sync);
        cx.notify();
    }

    /// Debug: `onboarding`, `onboarding-autofill`, `onboarding-done`.
    #[cfg(debug_assertions)]
    pub fn demo_onboarding(&mut self, screen: &str, cx: &mut Context<Self>) {
        self.onboarding = Some(match screen {
            "onboarding-autofill" => Step::Autofill,
            "onboarding-done" => Step::Done,
            _ => Step::Sync,
        });
        cx.notify();
    }

    fn onboarding_go(&mut self, step: Option<Step>, cx: &mut Context<Self>) {
        // A shortcut being recorded on the autofill step ends with the page.
        self.stop_recording(cx);
        self.onboarding = step;
        if step.is_none() {
            self.view_epoch += 1;
            self.epoch_at = std::time::Instant::now();
        }
        cx.notify();
    }

    fn sync_on(&self) -> bool {
        self.cloud.account.is_some()
    }

    fn autofill_on(&self) -> bool {
        self.settings.quick_search || !crate::bridge::paired().is_empty()
    }

    pub(super) fn render_onboarding(&self, step: Step, cx: &mut Context<Self>) -> gpui::Div {
        let (glyph, title, subtitle, body): (&str, &str, &str, Vec<AnyElement>) = match step {
            Step::Sync => (
                "Cloud",
                t("Sync your devices"),
                t("Keep this vault up to date on your phone and other computers. Only a copy encrypted with your vault key leaves this device. You can skip this and turn it on later in Settings › Sync."),
                vec![self.render_sync(cx)],
            ),
            Step::Autofill => (
                "Sparkle",
                t("Fill passwords faster"),
                t("Choose how Keycove fills your logins. You can skip this and set it up later in Settings."),
                [self.render_system_autofill(cx), Some(self.render_browsers(cx)), self.render_quick_settings(cx)]
                    .into_iter()
                    .flatten()
                    .collect(),
            ),
            Step::Done => (
                "Check",
                t("You’re all set"),
                t("Your vault is ready. You can change any of these at any time in Settings."),
                vec![self.render_onboarding_summary(cx)],
            ),
        };
        let header = div()
            .flex()
            .items_start()
            .gap(px(14.))
            .pb(px(4.))
            .child(
                div()
                    .size(px(44.))
                    .flex_shrink_0()
                    .rounded(px(12.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(theme::alpha(theme::accent(), 0.16))
                    .border_1()
                    .border_color(theme::alpha(theme::accent(), 0.3))
                    .child(icon(glyph, accent_text(), 20.)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().mt(px(4.)).text_size(px(12.5)).line_height(px(18.)).text_color(rgb(DIM)).child(subtitle)),
            );
        let ready = match step {
            Step::Sync => self.sync_on(),
            Step::Autofill => self.autofill_on(),
            Step::Done => true,
        };
        let forward = match step {
            Step::Done => primary_button("onboarding-finish", t("Go to vault"))
                .px(px(18.))
                .on_click(cx.listener(|this, _, _, cx| this.onboarding_go(None, cx))),
            _ if ready => primary_button("onboarding-next", t("Continue"))
                .px(px(18.))
                .on_click(cx.listener(move |this, _, _, cx| this.onboarding_go(step.next(), cx))),
            _ => theme::secondary_button("onboarding-skip")
                .h(px(34.))
                .px(px(14.))
                .child(t("Skip for now"))
                .on_click(cx.listener(move |this, _, _, cx| this.onboarding_go(step.next(), cx))),
        };
        let back = step.back().map(|previous| {
            theme::secondary_button("onboarding-back")
                .h(px(34.))
                .px(px(14.))
                .child(icon("ChevronLeft", DIM, 13.))
                .child(t("Back"))
                .on_click(cx.listener(move |this, _, _, cx| this.onboarding_go(Some(previous), cx)))
        });
        let skip_all = (step != Step::Done).then(|| {
            theme::tabbable(div().id("onboarding-skip-all"))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(6.))
                .text_size(px(12.))
                .text_color(rgb(MUTE))
                .cursor_pointer()
                .hover(|style| style.text_color(rgb(DIM)))
                .child(t("Skip setup"))
                .on_click(cx.listener(|this, _, _, cx| this.onboarding_go(None, cx)))
        });
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(24.))
                    .pt(px(16.))
                    .flex()
                    .items_start()
                    .child(div().flex_1())
                    .child(progress(step.index()))
                    .child(div().flex_1().flex().justify_end().children(skip_all)),
            )
            .child(
                div()
                    .id("onboarding-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div().w_full().px(px(24.)).pt(px(22.)).pb(px(16.)).flex().justify_center().child(column(crate::motion::enter(
                            div().flex().flex_col().gap(px(12.)).child(header).children(body),
                            SharedString::from(format!("onboarding-{step:?}")),
                            6.,
                        ))),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(24.))
                    .py(px(14.))
                    .border_t_1()
                    .border_color(theme::edge())
                    .flex()
                    .justify_center()
                    .child(column(div().flex().items_center().gap(px(8.)).children(back).child(div().flex_1()).child(forward))),
            )
            .children(self.render_conflict(cx))
            .children(self.toast.as_ref().map(|(text, _)| super::toast(text.clone(), SharedString::from(format!("toast-{}", self.toast_serial)))))
    }

    /// macOS: the AutoFill extension bundled with team-signed builds, turned on in System Settings.
    fn render_system_autofill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !crate::bridge::system_autofill() {
            return None;
        }
        #[cfg(target_os = "macos")]
        {
            let body = div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(11.5))
                        .text_color(rgb(DIM))
                        .child(t("Open System Settings › General › AutoFill & Passwords and turn on Keycove.")),
                )
                .child(
                    theme::secondary_button("open-autofill-settings")
                        .child(icon("ExternalLink", DIM, 13.))
                        .child(t("Open AutoFill settings"))
                        .on_click(cx.listener(|_, _, _, cx| cx.open_url(AUTOFILL_SETTINGS))),
                );
            Some(super::settings_page::section(
                "Passkey",
                t("System AutoFill"),
                t("Fill passwords, passkeys and 2FA codes in Safari and other apps, right from the field."),
                body.into_any_element(),
            ))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = cx;
            None
        }
    }

    fn render_onboarding_summary(&self, cx: &mut Context<Self>) -> AnyElement {
        let line = |id: &'static str, glyph: &'static str, good: bool, title: String, detail: &'static str, back: Option<Step>| {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .py(px(9.))
                .child(icon(glyph, if good { accent_text() } else { MUTE }, 16.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(title))
                        .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(detail)),
                )
                .child(if good {
                    icon("Check", accent_text(), 14.).into_any_element()
                } else {
                    match back {
                        Some(step) => theme::secondary_button(id)
                            .child(t("Set up"))
                            .on_click(cx.listener(move |this, _, _, cx| this.onboarding_go(Some(step), cx)))
                            .into_any_element(),
                        None => div().into_any_element(),
                    }
                })
                .into_any_element()
        };
        let sync = match &self.cloud.account {
            Some((provider, _)) => line("summary-sync", "Cloud", true, tr!("Syncing with {provider}", provider = provider.name()), t("Changes reach your other devices by themselves."), None),
            None => line("summary-sync", "Cloud", false, t("Sync is off").to_owned(), t("Turn it on anytime in Settings › Sync."), Some(Step::Sync)),
        };
        let browsers = crate::bridge::paired().len();
        let browser = if browsers > 0 {
            line("summary-browser", "Globe", true, tr!("{count} {count|browser|browsers} connected", count = browsers), t("Keycove fills logins and offers to save new ones."), None)
        } else {
            line("summary-browser", "Globe", false, t("No browser connected").to_owned(), t("Add the extension anytime in Settings › Browser."), Some(Step::Autofill))
        };
        let quick = cfg!(any(windows, target_os = "macos", target_os = "linux")).then(|| {
            if self.settings.quick_search {
                let keys = self.settings.quick_shortcut.parts().join(" + ");
                line("summary-quick", "Search", true, tr!("Quick search: {keys}", keys), t("Press it in any app to find a login."), None)
            } else {
                line("summary-quick", "Search", false, t("Quick search is off").to_owned(), t("Turn it on anytime in Settings › General."), Some(Step::Autofill))
            }
        });
        let system = crate::bridge::system_autofill().then(|| {
            line("summary-system", "Passkey", false, t("System AutoFill").to_owned(), t("Turn on Keycove in System Settings › General › AutoFill & Passwords."), None)
        });
        well()
            .px(px(14.))
            .py(px(4.))
            .flex()
            .flex_col()
            .child(line("summary-vault", "Lock", true, t("Vault ready").to_owned(), t("Only your master password opens it. No one can recover it for you."), None))
            .child(sync)
            .child(browser)
            .children(quick)
            .children(system)
            .into_any_element()
    }
}
