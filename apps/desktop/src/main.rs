#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod bridge;
mod card_art;
mod cards;
mod cloud;
#[cfg(debug_assertions)]
mod demo;
mod editor;
mod generator_view;
mod hello;
mod platform;
mod secure_input;
mod shell;
mod store;
mod theme;
mod titlebar;
mod vault_view;

use gpui::{
    App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, rgb,
    rgba, size,
};

fn main() {
    platform::harden_process();
    // A second launch only brings the running copy forward.
    let Some(launch) = shell::claim() else {
        return;
    };
    platform::refresh_autostart();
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
                theme.colors.background = rgb(theme::FIELD).into();
                theme.colors.popover = rgb(theme::RAISED).into();
                theme.colors.foreground = rgb(theme::TEXT).into();
                theme.colors.border = rgb(theme::LINE).into();
                theme.colors.input = rgb(theme::LINE).into();
                theme.colors.ring = rgb(theme::ACCENT).into();
                theme.colors.muted = rgb(theme::RAISED).into();
                theme.colors.muted_foreground = rgb(theme::MUTE).into();
                theme.colors.accent = rgb(theme::HOVER).into();
                theme.colors.primary = rgb(theme::ACCENT).into();
                theme.colors.primary_hover = rgb(theme::ACCENT_HOVER).into();
                theme.colors.primary_foreground = rgb(theme::ON_ACCENT).into();
                theme.colors.scrollbar = rgba(0x00000000).into();
                theme.colors.scrollbar_thumb = rgb(theme::LINE_STRONG).into();
                theme.colors.scrollbar_thumb_hover = rgb(theme::MUTE).into();
                theme.colors.caret = rgb(theme::ACCENT_TEXT).into();
                theme.colors.selection = theme::alpha(theme::ACCENT, 0.35);
            }
            if let Err(error) = cx.text_system().add_fonts(theme::fonts()) {
                eprintln!("Cannot load Geist: {error}");
            }
            let mut bounds = Bounds::centered(None, size(px(1080.), px(700.)), cx);
            // Demo runs open off screen and unfocused, so screenshots do not disturb the desktop.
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
                    window_min_size: Some(size(px(860.), px(560.))),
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
