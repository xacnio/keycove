//! The apps a login is used in besides its sites: picked from the windows open now, or typed in
//! for any platform (a phone app by its package or bundle id). Quick search puts the login first
//! when the shortcut is pressed in one of them.

use keycove_i18n::{t, tr};
use super::Editor;
use crate::theme::{self, accent_text, DIM, MUTE, icon, icon_button, px};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Window, div};
use crate::theme::rgb;
use gpui_component::input::{Input, InputState};
use keycove_core::apps::{AppLink, Focus, Platform, app_stem};

/// The form for typing an app in.
pub(super) struct AppForm {
    platform: Platform,
    id: Entity<InputState>,
    title: Entity<InputState>,
    name: Entity<InputState>,
}

pub(crate) fn platform_glyph(platform: Platform) -> &'static str {
    match platform {
        Platform::Windows | Platform::Macos | Platform::Linux => "Monitor",
        Platform::Android | Platform::Ios => "Phone",
    }
}

/// "Windows · discord.exe · başlıkta “Sunucu”", for under an app's name.
pub(crate) fn describe(link: &AppLink) -> String {
    let mut parts = vec![link.platform.label().to_owned()];
    if !link.id.is_empty() && link.id != link.name {
        parts.push(link.id.clone());
    }
    if !link.title.is_empty() {
        parts.push(tr!("title contains “{title}”", title = link.title));
    }
    parts.join(" · ")
}

impl Editor {
    /// Opens the list of programs with windows now. Browsers are left out: a site belongs in the
    /// address field, and linking the browser itself would match every page.
    fn pick_window(&mut self, cx: &mut Context<Self>) {
        self.app_form = None;
        let windows: Vec<Focus> = crate::global_key::open_windows().into_iter().filter(|focus| !focus.is_browser()).collect();
        self.app_windows = Some(windows);
        cx.notify();
    }

    fn add_window(&mut self, focus: &Focus, cx: &mut Context<Self>) {
        let link = AppLink { platform: focus.platform, id: focus.app.clone(), title: String::new(), name: app_stem(&focus.app) };
        if !self.apps.iter().any(|known| known.platform == link.platform && known.id.eq_ignore_ascii_case(&link.id)) {
            self.apps.push(link);
        }
        self.app_windows = None;
        cx.notify();
    }

    fn open_app_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.app_windows = None;
        let input = |placeholder: &str, window: &mut Window, cx: &mut Context<Self>| {
            let placeholder = placeholder.to_owned();
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let platform = Platform::current();
        let form = AppForm {
            platform,
            id: input(platform.id_label().1, window, cx),
            title: input(t("Optional text in the window title"), window, cx),
            name: input(t("Display name: Discord"), window, cx),
        };
        form.id.update(cx, |input, cx| input.focus(window, cx));
        self.app_form = Some(form);
        cx.notify();
    }

    /// Demo: the form, filled in for an iPhone app.
    #[cfg(debug_assertions)]
    pub fn demo_app_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_app_form(window, cx);
        self.set_form_platform(Platform::Ios, window, cx);
        if let Some(form) = &self.app_form {
            form.id.update(cx, |input, cx| input.set_value("com.hammerandchisel.discord", window, cx));
        }
    }

    fn set_form_platform(&mut self, platform: Platform, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.app_form {
            form.platform = platform;
            let example = platform.id_label().1;
            form.id.update(cx, |input, cx| input.set_placeholder(example, window, cx));
            if !platform.has_windows() {
                form.title.update(cx, |input, cx| input.set_value("", window, cx));
            }
        }
        cx.notify();
    }

    fn add_typed_app(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.app_form else {
            return;
        };
        let text = |input: &Entity<InputState>| input.read(cx).value().trim().to_owned();
        let link = AppLink {
            platform: form.platform,
            id: text(&form.id),
            title: if form.platform.has_windows() { text(&form.title) } else { String::new() },
            name: text(&form.name),
        };
        if link.is_empty() {
            self.error = Some(if form.platform.has_windows() {
                t("Enter the app ID or part of the window title.").into()
            } else {
                t("Enter the app ID.").into()
            });
            cx.notify();
            return;
        }
        let name = if link.name.is_empty() && !link.id.is_empty() { app_stem(&link.id) } else { link.name.clone() };
        self.apps.push(AppLink { name, ..link });
        self.app_form = None;
        self.error = None;
        cx.notify();
    }

    pub(super) fn render_apps(&self, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.apps.iter().enumerate().map(|(index, link)| {
            div()
                .flex()
                .items_center()
                .gap(px(9.))
                .px(px(9.))
                .py(px(6.))
                .rounded(px(7.))
                .bg(rgb(theme::RAISED))
                .border_1()
                .border_color(rgb(theme::LINE))
                .child(icon(platform_glyph(link.platform), DIM, 14.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(theme::one_line(link.display().to_owned()).text_size(px(12.5)).font_weight(FontWeight::MEDIUM))
                        .child(theme::one_line(describe(link)).text_size(px(11.)).text_color(rgb(MUTE))),
                )
                .child(
                    icon_button(SharedString::from(format!("app-remove-{index}")), "X", MUTE).on_click(cx.listener(
                        move |this, _, _, cx| {
                            if index < this.apps.len() {
                                this.apps.remove(index);
                            }
                            cx.notify();
                        },
                    )),
                )
                .into_any_element()
        });
        let buttons = div()
            .flex()
            .gap(px(6.))
            .when(Platform::current() == Platform::Windows, |row| {
                row.child(
                    theme::secondary_button("app-from-window")
                        .h(px(28.))
                        .child(icon("Monitor", DIM, 13.))
                        .child(t("Choose an open window"))
                        .on_click(cx.listener(|this, _, _, cx| this.pick_window(cx))),
                )
            })
            .child(
                theme::secondary_button("app-typed")
                    .h(px(28.))
                    .child(icon("Plus", DIM, 13.))
                    .child(t("Add manually"))
                    .on_click(cx.listener(|this, _, window, cx| this.open_app_form(window, cx))),
            );
        div()
            .flex()
            .flex_col()
            .gap(px(7.))
            .child(
                div()
                    .child(div().text_size(px(11.5)).text_color(rgb(DIM)).child(t("Apps")))
                    .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(
                        t("Desktop and mobile apps where you use this login. It appears first when you open quick search in those apps."),
                    )),
            )
            .children(rows)
            .children(self.render_window_list(cx))
            .children(self.render_app_form(cx))
            .when(self.app_windows.is_none() && self.app_form.is_none(), |column| column.child(buttons))
            .into_any_element()
    }

    fn render_window_list(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let windows = self.app_windows.as_ref()?;
        let mut list = div()
            .id("app-windows")
            .max_h(px(220.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(4.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(theme::LINE_STRONG))
            .bg(theme::field());
        if windows.is_empty() {
            list = list.child(div().p(px(8.)).text_size(px(12.)).text_color(rgb(MUTE)).child(t("No open windows found.")));
        }
        for (index, focus) in windows.iter().enumerate() {
            let chosen = focus.clone();
            list = list.child(
                div()
                    .id(SharedString::from(format!("app-window-{index}")))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme::hover()))
                    .child(icon("Monitor", MUTE, 13.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(theme::one_line(app_stem(&focus.app)).text_size(px(12.5)).font_weight(FontWeight::MEDIUM))
                            .child(theme::one_line(format!("{} · {}", focus.app, focus.title)).text_size(px(11.)).text_color(rgb(MUTE))),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.add_window(&chosen, cx))),
            );
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(list)
                .child(
                    div().flex().child(
                        theme::secondary_button("app-windows-cancel")
                            .h(px(26.))
                            .child(t("Cancel"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.app_windows = None;
                                cx.notify();
                            })),
                    ),
                )
                .into_any_element(),
        )
    }

    fn render_app_form(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let form = self.app_form.as_ref()?;
        let platform = form.platform;
        let (id_label, _) = platform.id_label();
        let label = |text: &'static str| div().text_size(px(11.)).text_color(rgb(DIM)).child(text);
        let platforms = div().flex().flex_wrap().gap(px(5.)).children(Platform::ALL.map(|choice| {
            theme::choice(SharedString::from(format!("app-platform-{}", choice.label())), choice == platform)
                .child(icon(platform_glyph(choice), if choice == platform { accent_text() } else { MUTE }, 12.))
                .child(choice.label())
                .on_click(cx.listener(move |this, _, window, cx| this.set_form_platform(choice, window, cx)))
        }));
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(10.))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(theme::LINE_STRONG))
                .bg(theme::field())
                .child(platforms)
                .child(div().flex().flex_col().gap(px(4.)).child(label(id_label)).child(Input::new(&form.id).h(px(32.))))
                .when(platform.has_windows(), |column| {
                    column.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(label(t("Window title contains")))
                            .child(Input::new(&form.title).h(px(32.)))
                            .child(div().text_size(px(10.5)).text_color(rgb(MUTE)).child(
                                t("If you use multiple accounts in one app, enter text such as a server name to prioritize this login only in matching windows."),
                            )),
                    )
                })
                .child(div().flex().flex_col().gap(px(4.)).child(label(t("Name"))).child(Input::new(&form.name).h(px(32.))))
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(
                            theme::primary_button("app-add", t("Add"))
                                .h(px(28.))
                                .on_click(cx.listener(|this, _, _, cx| this.add_typed_app(cx))),
                        )
                        .child(
                            theme::secondary_button("app-form-cancel")
                                .h(px(28.))
                                .child(t("Cancel"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.app_form = None;
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element(),
        )
    }
}
