#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod bridge;
mod cloud;
#[cfg(debug_assertions)]
mod demo;
mod editor;
mod generator_view;
mod hello;
mod platform;
mod secure_input;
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
    Application::new()
        .with_assets(theme::Assets)
        .run(|cx: &mut App| {
            gpui_component::init(cx);
            gpui_component::Theme::change(gpui_component::ThemeMode::Dark, None, cx);
            {
                let theme = gpui_component::Theme::global_mut(cx);
                theme.font_family = "Geist".into();
                theme.font_size = px(16.);
                theme.colors.background = rgba(0x00000000).into();
                theme.colors.popover = rgb(0x1b1d26).into();
                theme.colors.foreground = rgb(theme::TEXT).into();
                theme.colors.border = rgba(0xffffff1e).into();
                theme.colors.input = rgba(0xffffff1e).into();
                theme.colors.muted_foreground = rgb(theme::MUTE).into();
                theme.colors.caret = rgb(theme::ACCENT).into();
                theme.colors.selection = theme::alpha(theme::ACCENT, 0.3);
            }
            if let Err(error) = cx.text_system().add_fonts(theme::fonts()) {
                eprintln!("Cannot load Geist: {error}");
            }
            let mut bounds = Bounds::centered(None, size(px(1080.), px(700.)), cx);
            // Demo runs open off screen and unfocused, so screenshots do not disturb the desktop.
            #[cfg(debug_assertions)]
            let quiet = demo::enabled() && std::env::var_os("KEYCOVE_OFFSCREEN").is_some();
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
                    focus: !quiet,
                    ..Default::default()
                },
                |window, cx| {
                    theme::set_glass(platform::frost(window));
                    platform::exclude_from_capture(window);
                    let root = cx.new(|cx| app::Keycove::new(window, cx));
                    cx.new(|cx| gpui_component::Root::new(root, window, cx))
                },
            )
            .expect("open the Keycove window");
            if !quiet {
                cx.activate(true);
            }
        });
}
