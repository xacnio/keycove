//! Settings › Profiles: the separate vaults on this device (each with its own master password,
//! items, sync and look), and the switcher at the top of the sidebar once there is more than one.
//! Switching and adding go to the root view, which locks this vault first.

use super::settings_page::section;
use super::{VaultEvent, VaultView};
use crate::profile_switcher::{self, Pick, Switcher, dot};
use crate::store;
use crate::theme::{self, DANGER, DIM, MUTE, TEXT, icon, primary_button, px, rgb};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, FontWeight, SharedString, Subscription, Window, div};
use gpui_component::input::{Input, InputEvent, InputState};
use keycove_core::profiles::{self, Profile};
use keycove_i18n::{t, tr};

#[derive(Default)]
pub(super) struct State {
    /// The sidebar's list of profiles.
    switcher: Switcher,
    /// The profile being edited or asked about.
    ask: Option<Ask>,
    error: Option<SharedString>,
}

enum Ask {
    /// Its name and colour.
    Edit {
        id: String,
        name: Entity<InputState>,
        _subscription: Subscription,
    },
    /// Asked once more before it goes with its vault.
    Remove { id: String },
}

impl Ask {
    fn id(&self) -> &str {
        match self {
            Ask::Edit { id, .. } | Ask::Remove { id } => id,
        }
    }
}

impl VaultView {
    fn profile_switcher(&mut self) -> &mut Switcher {
        &mut self.profiles_page.switcher
    }

    /// At the top of the sidebar while there is more than one profile: the one in use, and a
    /// click away, the others.
    pub(super) fn render_sidebar_profile(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let profiles = store::profiles();
        if !profiles.several() {
            return None;
        }
        Some(
            div()
                .w_full()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .px(px(8.))
                .pt(px(8.))
                .child(profile_switcher::switcher(
                    "sidebar-profile",
                    &profiles,
                    Self::profile_switcher,
                    self.profiles_page.switcher.is_open(),
                    |_, pick, _, cx| match pick {
                        Pick::Profile(id) => cx.emit(VaultEvent::SwitchProfile(id)),
                        Pick::Add => cx.emit(VaultEvent::AddProfile),
                    },
                    true,
                    cx,
                ))
                .into_any_element(),
        )
    }

    fn edit_profile(&mut self, profile: &Profile, window: &mut Window, cx: &mut Context<Self>) {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(t("Profile name")).default_value(profile.name.clone()));
        let subscription = cx.subscribe(&name, |this, _, event: &InputEvent, cx| match event {
            InputEvent::PressEnter { .. } => this.save_profile_name(cx),
            InputEvent::Change => {
                this.profiles_page.error = None;
                cx.notify();
            }
            _ => {}
        });
        name.update(cx, |field, cx| field.focus(window, cx));
        self.profiles_page.error = None;
        self.profiles_page.ask = Some(Ask::Edit { id: profile.id.clone(), name, _subscription: subscription });
        cx.notify();
    }

    fn save_profile_name(&mut self, cx: &mut Context<Self>) {
        let Some(Ask::Edit { id, name, .. }) = &self.profiles_page.ask else {
            return;
        };
        let (id, typed) = (id.clone(), name.read(cx).value().to_string());
        match store::change_profiles(|profiles| profiles.rename(&id, &typed)) {
            Ok(()) => self.profiles_page.ask = None,
            Err(error) => self.profiles_page.error = Some(error.into()),
        }
        cx.notify();
    }

    fn set_profile_color(&mut self, id: &str, color: u32, cx: &mut Context<Self>) {
        if let Err(error) = store::change_profiles(|profiles| profiles.set_color(id, color)) {
            self.profiles_page.error = Some(error.into());
        }
        cx.notify();
    }

    fn ask_remove_profile(&mut self, id: String, cx: &mut Context<Self>) {
        self.profiles_page.error = None;
        // The one in use, and the first (its files are the data folder's own), stay.
        if id == store::active_profile() || id == profiles::FIRST {
            self.profiles_page.ask = None;
            self.profiles_page.error = Some(t("Switch to another profile first. The first profile can’t be removed, but it can be reset from its settings.").into());
        } else {
            self.profiles_page.ask = Some(Ask::Remove { id });
        }
        cx.notify();
    }

    fn remove_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        let root = store::app_dir();
        match store::change_profiles(|profiles| profiles.remove(&root, id)) {
            Ok(()) => {
                crate::hello::forget_profile(id);
                self.profiles_page.ask = None;
            }
            Err(error) => self.profiles_page.error = Some(error.into()),
        }
        cx.notify();
    }

    fn close_profile_ask(&mut self, cx: &mut Context<Self>) {
        self.profiles_page.ask = None;
        self.profiles_page.error = None;
        cx.notify();
    }

    /// Demo screens: Settings › Profiles (`profiles`), editing the second profile
    /// (`profiles-edit`), asking before removing it (`profiles-remove`), the first one's refusal
    /// (`profiles-blocked`) and the sidebar's list (`profiles-menu`).
    #[cfg(debug_assertions)]
    pub(super) fn demo_profiles(&mut self, page: &str, window: &mut Window, cx: &mut Context<Self>) {
        if page == "profiles-menu" {
            self.profiles_page.switcher = Switcher::default();
            self.profile_switcher().toggle();
            return;
        }
        self.set_category(super::Category::Settings, cx);
        self.settings_page.section = super::settings_page::Section::Profiles;
        let profiles = store::profiles();
        let Some(second) = profiles.list.iter().find(|profile| profile.id != profiles.active).cloned() else {
            return;
        };
        match page {
            "profiles-edit" => self.edit_profile(&second, window, cx),
            "profiles-remove" => self.ask_remove_profile(second.id, cx),
            "profiles-blocked" => self.ask_remove_profile(profiles.active.clone(), cx),
            _ => {}
        }
    }

    pub(super) fn render_profiles(&self, cx: &mut Context<Self>) -> AnyElement {
        let profiles = store::profiles();
        let asked = self.profiles_page.ask.as_ref().map(Ask::id);
        let rows = profiles.list.iter().map(|profile| {
            let active = profile.id == profiles.active;
            let open = asked == Some(profile.id.as_str());
            let edit = {
                let profile = profile.clone();
                theme::icon_button(SharedString::from(format!("profile-edit-{}", profile.id)), "Pencil", DIM)
                    .tooltip(|window, cx| gpui_component::tooltip::Tooltip::new(t("Rename profile")).build(window, cx))
                    .on_click(cx.listener(move |this, _, window, cx| this.edit_profile(&profile, window, cx)))
            };
            let remove = {
                let id = profile.id.clone();
                theme::icon_button(SharedString::from(format!("profile-remove-{}", profile.id)), "Trash", DIM)
                    .tooltip(|window, cx| gpui_component::tooltip::Tooltip::new(t("Remove profile")).build(window, cx))
                    .on_click(cx.listener(move |this, _, _, cx| this.ask_remove_profile(id.clone(), cx)))
            };
            let switch = (!active).then(|| {
                let id = profile.id.clone();
                theme::secondary_button(SharedString::from(format!("profile-switch-{}", profile.id)))
                    .h(px(28.))
                    .px(px(10.))
                    .text_size(px(12.))
                    .child(tr!("Switch to {name}", name = profile.name.clone()))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(VaultEvent::SwitchProfile(id.clone()))))
            });
            let head = div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(dot(profile.color, 12.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(TEXT))
                                .child(profile.name.clone()),
                        )
                        .when(active, |name| {
                            name.child(
                                div()
                                    .px(px(7.))
                                    .py(px(1.))
                                    .rounded_full()
                                    .bg(theme::alpha(theme::accent(), 0.18))
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(theme::accent_text()))
                                    .child(t("In use")),
                            )
                        }),
                )
                .children(switch)
                .child(edit)
                .child(remove);
            let body = match self.profiles_page.ask.as_ref().filter(|_| open) {
                Some(Ask::Edit { id, name, .. }) => Some(self.render_profile_editor(id, profile.color, name, cx)),
                Some(Ask::Remove { id }) => Some(self.render_profile_removal(id, &profile.name, cx)),
                None => None,
            };
            theme::well()
                .p(px(12.))
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(head)
                .children(body)
        });
        let full = profiles.list.len() >= profiles::MAX;
        let body = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(rows)
            .children(self.profiles_page.error.clone().map(|error| {
                div().text_size(px(12.)).line_height(px(17.)).text_color(rgb(DANGER)).child(error)
            }))
            .child(
                div().pt(px(4.)).flex().child(
                    theme::secondary_button("profile-add")
                        .h(px(32.))
                        .px(px(12.))
                        .when(full, |button| button.opacity(0.45))
                        .child(icon("Plus", DIM, 13.))
                        .child(t("Add profile"))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            if !full {
                                cx.emit(VaultEvent::AddProfile);
                            }
                        })),
                ),
            )
            .into_any_element();
        section(
            "Users",
            t("Profiles"),
            t("Separate vaults on this device, each with its own master password, items, sync and look. Nothing of one shows in another."),
            body,
        )
    }

    fn render_profile_editor(&self, id: &str, current: u32, name: &Entity<InputState>, cx: &mut Context<Self>) -> AnyElement {
        let swatches = profiles::COLORS.iter().map(|&color| {
            let on = color == current;
            let id = id.to_owned();
            theme::tabbable(div().id(SharedString::from(format!("profile-color-{color:06x}"))))
                .size(px(24.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .border_2()
                .border_color(if on { theme::ink(0.7) } else { gpui::transparent_black() })
                .child(dot(color, 16.))
                .on_click(cx.listener(move |this, _, _, cx| this.set_profile_color(&id, color, cx)))
        });
        let label = |text: &'static str| div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(MUTE)).child(text);
        div()
            .pl(px(22.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(label(t("Rename profile")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().child(Input::new(name).h(px(32.))))
                    .child(
                        primary_button("profile-save", t("Save"))
                            .h(px(32.))
                            .on_click(cx.listener(|this, _, _, cx| this.save_profile_name(cx))),
                    )
                    .child(
                        theme::secondary_button("profile-edit-cancel")
                            .h(px(32.))
                            .px(px(12.))
                            .child(t("Cancel"))
                            .on_click(cx.listener(|this, _, _, cx| this.close_profile_ask(cx))),
                    ),
            )
            .child(label(t("Color")))
            .child(div().flex().items_center().gap(px(6.)).children(swatches))
            .into_any_element()
    }

    fn render_profile_removal(&self, id: &str, name: &str, cx: &mut Context<Self>) -> AnyElement {
        let id = id.to_owned();
        div()
            .pl(px(22.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .text_color(rgb(DIM))
                    .child(tr!("The vault of “{name}” and everything of it on this device are deleted. Its copies in the sync account stay.", name)),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        theme::secondary_button("profile-remove-yes")
                            .h(px(32.))
                            .px(px(12.))
                            .border_color(rgb(DANGER))
                            .text_color(rgb(DANGER))
                            .child(icon("Trash", DANGER, 13.))
                            .child(t("Remove profile"))
                            .on_click(cx.listener(move |this, _, _, cx| this.remove_profile(&id, cx))),
                    )
                    .child(
                        theme::secondary_button("profile-remove-cancel")
                            .h(px(32.))
                            .px(px(12.))
                            .child(t("Cancel"))
                            .on_click(cx.listener(|this, _, _, cx| this.close_profile_ask(cx))),
                    ),
            )
            .into_any_element()
    }
}
