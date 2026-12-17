#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod app_icon;
mod bridge;
mod card_art;
mod cards;
mod cloud;
#[cfg(debug_assertions)]
mod demo;
mod editor;
mod generator_view;
mod global_key;
mod hello;
mod item_kinds;
mod motion;
mod platform;
mod quick;
mod secure_input;
mod shell;
mod site_icon;
mod ssh_agent;
mod store;
mod symbols;
mod theme;
mod titlebar;
mod vault_view;

use gpui::{
    App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, rgb, rgba, size,
};
use crate::theme::px;

fn main() {
    platform::harden_process();
    // A second launch only brings the running copy forward.
    let Some(launch) = shell::claim() else {
        return;
    };
    platform::refresh_autostart();
    let settings = store::load_settings();
    keycove_i18n::set(settings.lang());
    theme::set_accent(&settings.accent);
    theme::set_backdrop(&settings.backdrop);
    theme::set_picture_look(settings.picture_blur, settings.picture_dim);
    app_icon::set(&settings.app_icon);
    let hidden = launch.hidden;
    Application::new()
        .with_assets(theme::Assets)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            gpui_component::Theme::change(gpui_component::ThemeMode::Dark, None, cx);
            {
                let theme = gpui_component::Theme::global_mut(cx);
                theme.font_family = "Geist".into();
                theme.font_size = px(16.);
                theme.radius = px(8.);
                theme.shadow = false;
                // Text fields use `background`; the window paints its own.
                theme.colors.background = theme::field();
                theme.colors.popover = rgb(theme::RAISED).into();
                theme.colors.foreground = rgb(theme::TEXT).into();
                theme.colors.border = rgb(theme::LINE).into();
                theme.colors.input = rgb(theme::LINE).into();
                theme.colors.muted = theme::raised();
                theme.colors.muted_foreground = rgb(theme::MUTE).into();
                theme.colors.accent = theme::hover();
                theme.colors.primary_foreground = rgb(theme::ON_ACCENT).into();
                theme.colors.scrollbar = rgba(0x00000000).into();
                theme.colors.scrollbar_thumb = rgb(theme::LINE_STRONG).into();
                theme.colors.scrollbar_thumb_hover = rgb(theme::MUTE).into();
            }
            theme::apply_component_theme(cx);
            if let Err(error) = cx.text_system().add_fonts(theme::fonts()) {
                eprintln!("Cannot load Geist: {error}");
            }
            // The designed size, grown with the text size but never past the screen (taskbar included).
            let (mut window_size, mut min_size) = (size(px(1080.), px(700.)), size(px(860.), px(560.)));
            if let Some(screen) = cx.primary_display().map(|display| display.bounds().size) {
                let fit = |wanted: gpui::Pixels, room: gpui::Pixels| if wanted > room { room } else { wanted };
                window_size = size(fit(window_size.width, screen.width * 0.94), fit(window_size.height, screen.height * 0.86));
                min_size = size(fit(min_size.width, window_size.width), fit(min_size.height, window_size.height));
            }
            let mut bounds = Bounds::centered(None, window_size, cx);            // Demo runs open off screen and unfocused, so screenshots do not disturb the desktop.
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
                        traffic_light_position: None,
                    }),
                    window_decorations: cfg!(target_os = "linux").then_some(gpui::WindowDecorations::Client),
                    focus: !quiet && !hidden,
                    show: !hidden,
                    ..Default::default()
                },
                |window, cx| {
                    platform::dark_frame(window);
                    platform::set_window_icon(window);
                    theme::set_frosted(platform::frost(window));
                    platform::exclude_from_capture(window);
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
