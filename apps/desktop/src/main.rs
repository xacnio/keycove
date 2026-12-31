#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

mod app;
mod app_icon;
mod attempts;
mod autotype;
mod bridge;
mod capture;
mod card_art;
mod cards;
mod cloud;
mod corner;
#[cfg(debug_assertions)]
mod demo;
mod editor;
mod generator_view;
mod global_key;
mod hello;
mod identity_store;
mod item_kinds;
#[cfg(unix)]
mod keychain;
mod motion;
mod notify;
mod platform;
mod problems;
mod profile_switcher;
mod quick;
mod rollback;
mod secure_input;
mod settled;
mod shell;
#[cfg(windows)]
mod shortcuts;
mod sign_in_link;
mod program_icon;
mod site_icon;
mod slider;
mod ssh_agent;
#[cfg(windows)]
mod startup_task;
mod store;
mod symbols;
mod tag_icons;
mod theme;
mod titlebar;
#[cfg(windows)]
mod tpm;
mod tray_art;
mod update;
mod vault_view;

use gpui::{App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, size};
use crate::theme::px;

fn main() {
    problems::start();
    platform::harden_process();
    // Started by the browser with Apple's sign-in link: pass it to the running copy.
    #[cfg(not(target_os = "macos"))]
    if let Some(link) = sign_in_link::from_arguments() {
        #[cfg(unix)]
        sign_in_link::hide_arguments();
        sign_in_link::forward(&link);
        return;
    }
    let Some(launch) = shell::claim() else {
        return;
    };
    #[cfg(not(target_os = "macos"))]
    sign_in_link::listen(launch.sender.clone());
    platform::refresh_autostart();
    let settings = store::load_settings();
    keycove_i18n::set(settings.lang());
    #[cfg(debug_assertions)]
    if let Some(lang) = demo::sample_lang().and_then(|lang| keycove_i18n::Lang::from_code(&lang)) {
        keycove_i18n::set(lang);
    }
    theme::set_accent(&settings.accent);
    theme::set_choice(settings.theme);
    theme::set_backdrop(&settings.backdrop);
    theme::set_picture_look(settings.picture_blur, settings.picture_dim);
    app_icon::set(&settings.app_icon);
    let hidden = launch.hidden;
    // macOS: Dock click reopens a window closed to the menu bar.
    let reopen = launch.sender.clone();
    let application = Application::new().with_assets(theme::Assets);
    application.on_reopen(move |_| {
        let _ = reopen.unbounded_send(shell::Command::Show);
    });
    #[cfg(target_os = "macos")]
    {
        let links = launch.sender.clone();
        application.on_open_urls(move |urls| {
            for url in urls {
                sign_in_link::deliver(&url, &links);
            }
        });
    }
    application
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            theme::apply_component_theme(cx);
            // Left by a run that ended without its quit.
            identity_store::replace(Vec::new());
            // Wipe a copied secret still pending however the app ends.
            cx.on_app_quit(|cx| {
                platform::clear_pending_clipboard(cx);
                #[cfg(target_os = "macos")]
                identity_store::clear_on_quit();
                async {}
            })
            .detach();
            if let Err(error) = cx.text_system().add_fonts(theme::fonts()) {
                problems::note("app", "fonts", error);
            }
            // Grown with text size, capped at the screen's work area.
            let (mut window_size, mut min_size) = (size(px(1080.), px(700.)), size(px(860.), px(560.)));
            #[cfg(debug_assertions)]
            if let Some((width, height)) = demo::size() {
                window_size = size(px(width), px(height));
            }
            if let Some(screen) = cx.primary_display().map(|display| display.bounds().size) {
                let fit = |wanted: gpui::Pixels, room: gpui::Pixels| if wanted > room { room } else { wanted };
                window_size = size(fit(window_size.width, screen.width * 0.94), fit(window_size.height, screen.height * 0.86));
                min_size = size(fit(min_size.width, window_size.width), fit(min_size.height, window_size.height));
            }
            let mut bounds = Bounds::centered(None, window_size, cx); // Demo runs open off screen and unfocused.
            #[cfg(debug_assertions)]
            let quiet = demo::quiet();
            #[cfg(not(debug_assertions))]
            let quiet = false;
            if quiet {
                bounds.origin = gpui::point(px(-3000.), px(80.));
            }
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(min_size),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Keycove".into()),
                        appears_transparent: true,
                        traffic_light_position: cfg!(target_os = "macos").then(|| gpui::point(px(14.), px(13.))),
                    }),
                    window_decorations: cfg!(target_os = "linux").then_some(gpui::WindowDecorations::Client),
                    focus: !quiet && !hidden,
                    show: !hidden,
                    // Linux: ties the window to keycove.desktop.
                    app_id: Some("keycove".into()),
                    ..Default::default()
                },
                |window, cx| {
                    theme::follow(window, cx);
                    platform::set_window_icon(window);
                    platform::set_bundle_icon(false);
                    theme::set_frosted(platform::frost(window));
                    platform::apply_capture_protection(window);
                    let root = cx.new(|cx| app::Keycove::new(launch, window, cx));
                    cx.new(|cx| gpui_component::Root::new(root, window, cx))
                },
            )
            .expect("open the Keycove window");
            if !quiet && !hidden {
                cx.activate(true);
            }
        });
}
