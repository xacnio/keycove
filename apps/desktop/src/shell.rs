//! Keycove keeps running in the notification area (the menu bar on macOS): one running copy per
//! user, the tray icon and its menu. Closing the window hides it; the browser extension and the
//! auto-lock keep working.

use keycove_i18n::{Lang, current, t};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

/// Given by the Windows startup entry: start in the tray without showing the window.
pub const BACKGROUND_ARGUMENT: &str = "--background";

/// What the tray and later launches ask of the running app.
pub enum Command {
    Show,
    Lock,
    Quit,
}

pub struct Launch {
    /// Started with Windows: stay in the tray until asked.
    pub hidden: bool,
    pub sender: UnboundedSender<Command>,
    pub commands: UnboundedReceiver<Command>,
}

/// Claims this user's single running copy. Returns `None` after asking the copy that already
/// runs to show its window.
pub fn claim() -> Option<Launch> {
    let hidden = std::env::args_os().any(|argument| argument == BACKGROUND_ARGUMENT);
    let (sender, commands) = unbounded();
    #[cfg(debug_assertions)]
    let isolated = crate::demo::isolated();
    #[cfg(not(debug_assertions))]
    let isolated = false;
    #[cfg(windows)]
    if !isolated && !instance::claim(sender.clone(), !hidden) {
        return None;
    }
    let _ = isolated;
    Some(Launch {
        hidden,
        sender,
        commands,
    })
}

#[cfg(windows)]
mod instance {
    use super::Command;
    use futures::channel::mpsc::UnboundedSender;
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, INFINITE, SetEvent, WaitForSingleObject};
    use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
    use windows::core::HSTRING;

    /// Per user and session; development builds keep apart from an installed copy.
    fn name() -> String {
        let user = keycove_bridge::pipe::user_sid().unwrap_or_else(|_| "user".into());
        let build = if cfg!(debug_assertions) { "-dev" } else { "" };
        format!("Local\\Keycove-{user}{build}")
    }

    /// True when this is the first copy. A later copy gets false, and signals the first to show
    /// its window when `show` (not when it was started in the background).
    pub fn claim(sender: UnboundedSender<Command>, show_first: bool) -> bool {
        let name = name();
        // SAFETY: plain kernel object calls. Both handles stay open for the life of the process,
        // which is what holds the claim.
        unsafe {
            // The event comes first, so a later copy can always signal it, even while the first
            // is still starting.
            let Ok(show) = CreateEventW(None, false, false, &HSTRING::from(format!("{name}-show"))) else {
                return true;
            };
            let Ok(_mutex) = CreateMutexW(None, false, &HSTRING::from(name)) else {
                return true;
            };
            if GetLastError() == ERROR_ALREADY_EXISTS {
                if show_first {
                    // The user just started this copy, so it may hand the foreground on.
                    let _ = AllowSetForegroundWindow(ASFW_ANY);
                    let _ = SetEvent(show);
                }
                return false;
            }
            let raw = show.0 as isize;
            let _ = std::thread::Builder::new().name("keycove-instance".into()).spawn(move || {
                let show = HANDLE(raw as *mut _);
                while WaitForSingleObject(show, INFINITE) == WAIT_OBJECT_0 {
                    if sender.unbounded_send(Command::Show).is_err() {
                        break;
                    }
                }
            });
            true
        }
    }
}

/// The notification-area icon: a click shows Keycove, the menu offers open, lock and quit.
#[cfg(windows)]
pub struct Tray {
    icon: tray_icon::TrayIcon,
    show: tray_icon::menu::MenuItem,
    lock: tray_icon::menu::MenuItem,
    quit: tray_icon::menu::MenuItem,
    language: Lang,
    unlocked: Option<bool>,
    /// The app icon shown, by its resource id.
    resource: u16,
}

#[cfg(windows)]
impl Tray {
    pub fn new(sender: UnboundedSender<Command>) -> Result<Self, String> {
        use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
        use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
        crate::platform::dark_menus();
        let show = MenuItem::with_id("show", t("Open Keycove"), true, None);
        let lock = MenuItem::with_id("lock", t("Lock"), false, None);
        let quit = MenuItem::with_id("quit", t("Quit"), true, None);
        let menu = Menu::new();
        menu.append_items(&[&show, &lock, &PredefinedMenuItem::separator(), &quit])
            .map_err(|error| error.to_string())?;
        let clicks = sender.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = clicks.unbounded_send(Command::Show);
            }
        }));
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let command = match event.id().as_ref() {
                "show" => Command::Show,
                "lock" => Command::Lock,
                "quit" => Command::Quit,
                _ => return,
            };
            let _ = sender.unbounded_send(command);
        }));
        // The app icon chosen in the settings, embedded by build.rs, at the size the notification
        // area draws.
        let resource = crate::app_icon::current().resource;
        let side = crate::platform::small_icon_size();
        let image = Icon::from_resource(resource, Some((side, side))).map_err(|error| error.to_string())?;
        let icon = TrayIconBuilder::new()
            .with_icon(image)
            .with_tooltip("Keycove")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .map_err(|error| error.to_string())?;
        Ok(Self {
            icon,
            show,
            lock,
            quit,
            language: current(),
            unlocked: None,
            resource,
        })
    }

    /// Switches to the app icon chosen in the settings, if it changed.
    pub fn follow_app_icon(&mut self) {
        let resource = crate::app_icon::current().resource;
        if self.resource == resource {
            return;
        }
        self.resource = resource;
        self.show_face();
    }

    /// The app icon while the vault is open; greyed with a padlock while it is locked.
    fn show_face(&mut self) {
        let side = crate::platform::small_icon_size();
        let image = match self.unlocked {
            Some(false) => crate::tray_art::app_icon(side, true).and_then(|picture| {
                let (width, height) = picture.dimensions();
                tray_icon::Icon::from_rgba(picture.into_raw(), width, height).ok()
            }),
            _ => tray_icon::Icon::from_resource(self.resource, Some((side, side))).ok(),
        };
        if let Some(image) = image {
            let _ = self.icon.set_icon(Some(image));
        }
    }

    /// Keeps the tooltip and the lock entry in step with the vault.
    pub fn set_unlocked(&mut self, unlocked: bool) {
        let language = current();
        if self.language != language {
            self.language = language;
            self.show.set_text(t("Open Keycove"));
            self.lock.set_text(t("Lock"));
            self.quit.set_text(t("Quit"));
        } else if self.unlocked == Some(unlocked) {
            return;
        }
        let changed = self.unlocked != Some(unlocked);
        self.unlocked = Some(unlocked);
        self.lock.set_enabled(unlocked);
        let tooltip = if unlocked { t("Keycove · Unlocked") } else { t("Keycove · Locked") };
        let _ = self.icon.set_tooltip(Some(tooltip));
        if changed {
            self.show_face();
        }
    }
}

/// The menu-bar icon on macOS: the logo drawn the way the system draws its own (a template
/// image it tints for light and dark bars). A click opens the menu: open, lock and quit.
#[cfg(target_os = "macos")]
pub struct Tray {
    icon: tray_icon::TrayIcon,
    show: tray_icon::menu::MenuItem,
    lock: tray_icon::menu::MenuItem,
    quit: tray_icon::menu::MenuItem,
    language: Lang,
    unlocked: Option<bool>,
    /// The menu-bar logo, before the padlock goes on.
    picture: image::RgbaImage,
}

#[cfg(target_os = "macos")]
impl Tray {
    pub fn new(sender: UnboundedSender<Command>) -> Result<Self, String> {
        use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
        use tray_icon::{Icon, TrayIconBuilder};
        let show = MenuItem::with_id("show", t("Open Keycove"), true, None);
        let lock = MenuItem::with_id("lock", t("Lock"), false, None);
        let quit = MenuItem::with_id("quit", t("Quit"), true, None);
        let menu = Menu::new();
        menu.append_items(&[&show, &lock, &PredefinedMenuItem::separator(), &quit])
            .map_err(|error| error.to_string())?;
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let command = match event.id().as_ref() {
                "show" => Command::Show,
                "lock" => Command::Lock,
                "quit" => Command::Quit,
                _ => return,
            };
            let _ = sender.unbounded_send(command);
        }));
        let picture = image::load_from_memory(include_bytes!("../assets/macos/menubar.png"))
            .map_err(|error| error.to_string())?
            .into_rgba8();
        let (width, height) = picture.dimensions();
        let image = Icon::from_rgba(picture.clone().into_raw(), width, height).map_err(|error| error.to_string())?;
        let icon = TrayIconBuilder::new()
            .with_icon(image)
            .with_icon_as_template(true)
            .with_tooltip("Keycove")
            .with_menu(Box::new(menu))
            .build()
            .map_err(|error| error.to_string())?;
        Ok(Self {
            icon,
            show,
            lock,
            quit,
            language: current(),
            unlocked: None,
            picture,
        })
    }

    /// The menu bar shows the logo in the system's own tint, whatever app icon is chosen.
    pub fn follow_app_icon(&mut self) {}

    /// Keeps the tooltip and the lock entry in step with the vault.
    pub fn set_unlocked(&mut self, unlocked: bool) {
        let language = current();
        if self.language != language {
            self.language = language;
            self.show.set_text(t("Open Keycove"));
            self.lock.set_text(t("Lock"));
            self.quit.set_text(t("Quit"));
        } else if self.unlocked == Some(unlocked) {
            return;
        }
        let changed = self.unlocked != Some(unlocked);
        self.unlocked = Some(unlocked);
        self.lock.set_enabled(unlocked);
        let tooltip = if unlocked { t("Keycove · Unlocked") } else { t("Keycove · Locked") };
        let _ = self.icon.set_tooltip(Some(tooltip));
        if changed {
            let picture = crate::tray_art::template(self.picture.clone(), !unlocked);
            let (width, height) = picture.dimensions();
            if let Ok(image) = tray_icon::Icon::from_rgba(picture.into_raw(), width, height) {
                let _ = self.icon.set_icon_with_as_template(Some(image), true);
            }
        }
    }
}

/// Whether a tray icon is up: on Linux only when a panel shows StatusNotifierItems.
pub fn tray_shown() -> bool {
    TRAY_SHOWN.load(std::sync::atomic::Ordering::Relaxed)
}

static TRAY_SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The tray icon on Linux: a StatusNotifierItem, which KDE shows and GNOME with the AppIndicator
/// extension (Ubuntu's default). A click shows Keycove, the menu offers open, lock and quit.
#[cfg(all(unix, not(target_os = "macos")))]
pub struct Tray {
    handle: ksni::blocking::Handle<Indicator>,
    language: Lang,
    unlocked: Option<bool>,
    app_icon: &'static str,
}

#[cfg(all(unix, not(target_os = "macos")))]
struct Indicator {
    sender: UnboundedSender<Command>,
    unlocked: bool,
    icon: Vec<ksni::Icon>,
    labels: [String; 3],
    tooltip: String,
}

#[cfg(all(unix, not(target_os = "macos")))]
impl Indicator {
    fn send(&self, command: Command) {
        // On Wayland only a token from the tray host lets the window come to the front.
        if matches!(command, Command::Show) {
            if let Some(token) = ksni::current_xdg_activation_token() {
                gpui::set_activation_token(token);
            }
        }
        let _ = self.sender.unbounded_send(command);
    }

    /// The icon at the sizes panels draw, as ARGB.
    fn faces(locked: bool) -> Vec<ksni::Icon> {
        [22, 32, 48, 64]
            .into_iter()
            .filter_map(|side| crate::tray_art::app_icon(side, locked))
            .map(|picture| {
                let (width, height) = picture.dimensions();
                let mut data = picture.into_raw();
                for pixel in data.chunks_exact_mut(4) {
                    pixel.rotate_right(1);
                }
                ksni::Icon {
                    width: width as i32,
                    height: height as i32,
                    data,
                }
            })
            .collect()
    }

    fn labels() -> [String; 3] {
        [t("Open Keycove").into(), t("Lock").into(), t("Quit").into()]
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
impl ksni::Tray for Indicator {
    fn id(&self) -> String {
        "keycove".into()
    }

    fn title(&self) -> String {
        "Keycove".into()
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::ApplicationStatus
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icon.clone()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: self.tooltip.clone(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.send(Command::Show);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        let [show, lock, quit] = self.labels.clone();
        vec![
            StandardItem {
                label: show,
                activate: Box::new(|this: &mut Self| this.send(Command::Show)),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: lock,
                enabled: self.unlocked,
                activate: Box::new(|this: &mut Self| this.send(Command::Lock)),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            StandardItem {
                label: quit,
                activate: Box::new(|this: &mut Self| this.send(Command::Quit)),
                ..Default::default()
            }
            .into(),
        ]
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
impl Tray {
    pub fn new(sender: UnboundedSender<Command>) -> Result<Self, String> {
        use ksni::blocking::TrayMethods;
        let indicator = Indicator {
            sender,
            unlocked: false,
            icon: Indicator::faces(true),
            labels: Indicator::labels(),
            tooltip: t("Keycove · Locked").into(),
        };
        // No panel shows tray icons (GNOME without the extension): no tray, closing quits.
        let handle = indicator.spawn().map_err(|error| error.to_string())?;
        TRAY_SHOWN.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(Self {
            handle,
            language: current(),
            unlocked: None,
            app_icon: crate::app_icon::current().id,
        })
    }

    /// Keeps the icon, the tooltip and the lock entry in step with the vault.
    pub fn set_unlocked(&mut self, unlocked: bool) {
        let language = current();
        if self.language == language && self.unlocked == Some(unlocked) {
            return;
        }
        self.language = language;
        self.unlocked = Some(unlocked);
        self.handle.update(|indicator| {
            indicator.unlocked = unlocked;
            indicator.icon = Indicator::faces(!unlocked);
            indicator.labels = Indicator::labels();
            indicator.tooltip = if unlocked { t("Keycove · Unlocked") } else { t("Keycove · Locked") }.into();
        });
    }

    /// Switches to the app icon chosen in the settings, if it changed.
    pub fn follow_app_icon(&mut self) {
        let id = crate::app_icon::current().id;
        if self.app_icon == id {
            return;
        }
        self.app_icon = id;
        let locked = self.unlocked != Some(true);
        self.handle.update(|indicator| indicator.icon = Indicator::faces(locked));
    }
}
