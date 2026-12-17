//! Keycove keeps running in the notification area: one running copy per user, the tray icon and
//! its menu. Closing the window hides it; the browser extension and the auto-lock keep working.

#[cfg(windows)]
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
        let side = crate::platform::small_icon_size();
        if let Ok(image) = tray_icon::Icon::from_resource(resource, Some((side, side))) {
            let _ = self.icon.set_icon(Some(image));
            self.resource = resource;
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
        self.unlocked = Some(unlocked);
        self.lock.set_enabled(unlocked);
        let tooltip = if unlocked { t("Keycove · Unlocked") } else { t("Keycove · Locked") };
        let _ = self.icon.set_tooltip(Some(tooltip));
    }
}

/// Other systems have no tray yet: closing the window quits.
#[cfg(not(windows))]
pub struct Tray;

#[cfg(not(windows))]
impl Tray {
    pub fn new(_: UnboundedSender<Command>) -> Result<Self, String> {
        Err("no tray on this system".into())
    }

    pub fn set_unlocked(&mut self, _: bool) {}

    pub fn follow_app_icon(&mut self) {}
}
