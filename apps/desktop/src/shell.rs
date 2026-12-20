//! Keycove keeps running in the notification area (the menu bar on macOS): one running copy per
//! user, the tray icon and its menu. Closing the window hides it; the browser extension and the
//! auto-lock keep working.

use keycove_i18n::{Lang, current, t};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

/// Given by the Windows startup entry: start in the tray without showing the window.
pub const BACKGROUND_ARGUMENT: &str = "--background";

/// Given when a renewal notification is clicked (Windows starts Keycove through its link): open
/// the reminders' list.
pub const RENEWALS_ARGUMENT: &str = "--renewals";

/// What the tray and later launches ask of the running app.
pub enum Command {
    Show,
    Lock,
    Quit,
    /// A renewal notification was clicked: show the reminders due (after an unlock).
    Renewals,
    /// A profile picked in the tray's menu, by its id: switch to it and show the window.
    SwitchProfile(String),
}

/// The profiles the tray's menu lists above its own entries, to switch between without opening
/// the window first. Empty while the device has only one profile (as the switcher's pill).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ProfileMenu {
    /// Each profile's id and name, in the device's order. Names are the user's: never translated.
    list: Vec<(String, String)>,
    active: String,
}

impl ProfileMenu {
    pub fn of(profiles: &keycove_core::profiles::Profiles) -> Self {
        if !profiles.several() {
            return Self::default();
        }
        Self {
            list: profiles.list.iter().map(|profile| (profile.id.clone(), profile.name.clone())).collect(),
            active: profiles.active.clone(),
        }
    }
}

/// The menu id of a profile's entry: this, then the profile's id.
#[cfg(any(windows, target_os = "macos"))]
const PROFILE_ITEM: &str = "profile:";

/// What a click on the menu entry `id` asks (Windows and macOS).
#[cfg(any(windows, target_os = "macos"))]
fn menu_command(id: &str) -> Option<Command> {
    Some(match id {
        "show" => Command::Show,
        "lock" => Command::Lock,
        "quit" => Command::Quit,
        _ => Command::SwitchProfile(id.strip_prefix(PROFILE_ITEM)?.to_owned()),
    })
}

/// The profile entries at the top of the menu (Windows and macOS), the active one ticked, and
/// the separator under them.
#[cfg(any(windows, target_os = "macos"))]
#[derive(Default)]
struct ProfileItems {
    shown: ProfileMenu,
    items: Vec<tray_icon::menu::CheckMenuItem>,
    separator: Option<tray_icon::menu::PredefinedMenuItem>,
}

#[cfg(any(windows, target_os = "macos"))]
impl ProfileItems {
    fn show(&mut self, menu: &tray_icon::menu::Menu, wanted: ProfileMenu) {
        use tray_icon::menu::{CheckMenuItem, IsMenuItem, PredefinedMenuItem};
        if self.shown.list != wanted.list {
            for item in self.items.drain(..) {
                let _ = menu.remove(&item);
            }
            if let Some(separator) = self.separator.take() {
                let _ = menu.remove(&separator);
            }
            if !wanted.list.is_empty() {
                // A single "&" would mark an access key: "&&" shows one.
                self.items = wanted
                    .list
                    .iter()
                    .map(|(id, name)| CheckMenuItem::with_id(format!("{PROFILE_ITEM}{id}"), name.replace('&', "&&"), true, false, None))
                    .collect();
                let separator = PredefinedMenuItem::separator();
                let mut entries: Vec<&dyn IsMenuItem> = self.items.iter().map(|item| item as &dyn IsMenuItem).collect();
                entries.push(&separator);
                let _ = menu.prepend_items(&entries);
                self.separator = Some(separator);
            }
        }
        // Windows flips a clicked entry's tick itself: the tick stays on the active profile.
        for (item, (id, _)) in self.items.iter().zip(&wanted.list) {
            let on = *id == wanted.active;
            if item.is_checked() != on {
                item.set_checked(on);
            }
        }
        self.shown = wanted;
    }
}

pub struct Launch {
    /// Started with Windows: stay in the tray until asked.
    pub hidden: bool,
    /// Started from a renewal notification: show the reminders due.
    pub renewals: bool,
    pub sender: UnboundedSender<Command>,
    pub commands: UnboundedReceiver<Command>,
}

/// Claims this user's single running copy. Returns `None` after asking the copy that already
/// runs to show its window.
pub fn claim() -> Option<Launch> {
    let hidden = std::env::args_os().any(|argument| argument == BACKGROUND_ARGUMENT);
    let renewals = std::env::args_os().any(|argument| argument == RENEWALS_ARGUMENT);
    let (sender, commands) = unbounded();
    #[cfg(debug_assertions)]
    let isolated = crate::demo::isolated();
    #[cfg(not(debug_assertions))]
    let isolated = false;
    #[cfg(windows)]
    if !isolated && !instance::claim(sender.clone(), instance::Ask::from(hidden, renewals)) {
        return None;
    }
    let _ = isolated;
    Some(Launch {
        hidden,
        renewals,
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

    /// What a later copy asks of the first.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum Ask {
        /// Started in the background: nothing.
        Nothing,
        Show,
        /// Started from a renewal notification.
        Renewals,
    }

    impl Ask {
        pub fn from(hidden: bool, renewals: bool) -> Self {
            if renewals {
                Self::Renewals
            } else if hidden {
                Self::Nothing
            } else {
                Self::Show
            }
        }
    }

    /// Waits on `event` for the life of the process, sending `command` each time it is set.
    fn forward(event: HANDLE, sender: UnboundedSender<Command>, command: fn() -> Command) {
        let raw = event.0 as isize;
        let _ = std::thread::Builder::new().name("keycove-instance".into()).spawn(move || {
            let event = HANDLE(raw as *mut _);
            // SAFETY: the handle stays open for the life of the process.
            while unsafe { WaitForSingleObject(event, INFINITE) } == WAIT_OBJECT_0 {
                if sender.unbounded_send(command()).is_err() {
                    break;
                }
            }
        });
    }

    /// True when this is the first copy. A later copy gets false, and signals the first to show
    /// its window (not when it was started in the background), or its reminders.
    pub fn claim(sender: UnboundedSender<Command>, ask: Ask) -> bool {
        let name = name();
        // SAFETY: plain kernel object calls. Both handles stay open for the life of the process,
        // which is what holds the claim.
        unsafe {
            // The event comes first, so a later copy can always signal it, even while the first
            // is still starting.
            let Ok(show) = CreateEventW(None, false, false, &HSTRING::from(format!("{name}-show"))) else {
                return true;
            };
            let renewals = CreateEventW(None, false, false, &HSTRING::from(format!("{name}-renewals"))).ok();
            let Ok(_mutex) = CreateMutexW(None, false, &HSTRING::from(name)) else {
                return true;
            };
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let event = match ask {
                    Ask::Nothing => None,
                    Ask::Show => Some(show),
                    // A first copy from before this event existed still shows its window.
                    Ask::Renewals => renewals.or(Some(show)),
                };
                if let Some(event) = event {
                    // The user just started this copy, so it may hand the foreground on.
                    let _ = AllowSetForegroundWindow(ASFW_ANY);
                    let _ = SetEvent(event);
                }
                return false;
            }
            forward(show, sender.clone(), || Command::Show);
            if let Some(renewals) = renewals {
                forward(renewals, sender, || Command::Renewals);
            }
            true
        }
    }
}

/// The notification-area icon: a click shows Keycove, the menu offers the profiles (when there
/// are several), open, lock and quit.
#[cfg(windows)]
pub struct Tray {
    icon: tray_icon::TrayIcon,
    menu: tray_icon::menu::Menu,
    profiles: ProfileItems,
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
            if let Some(command) = menu_command(event.id().as_ref()) {
                let _ = sender.unbounded_send(command);
            }
        }));
        // The app icon chosen in the settings, embedded by build.rs, at the size the notification
        // area draws.
        let resource = crate::app_icon::current().resource;
        let side = crate::platform::small_icon_size();
        let image = Icon::from_resource(resource, Some((side, side))).map_err(|error| error.to_string())?;
        let icon = TrayIconBuilder::new()
            .with_icon(image)
            .with_tooltip("Keycove")
            .with_menu(Box::new(menu.clone()))
            .with_menu_on_left_click(false)
            .build()
            .map_err(|error| error.to_string())?;
        Ok(Self {
            icon,
            menu,
            profiles: ProfileItems::default(),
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

    /// Keeps the profile entries in step with the device's profiles.
    pub fn set_profiles(&mut self, profiles: ProfileMenu) {
        self.profiles.show(&self.menu, profiles);
    }
}

/// The menu-bar icon on macOS: the logo drawn the way the system draws its own (a template
/// image it tints for light and dark bars). A click opens the menu: the profiles (when there are
/// several), open, lock and quit.
#[cfg(target_os = "macos")]
pub struct Tray {
    icon: tray_icon::TrayIcon,
    menu: tray_icon::menu::Menu,
    profiles: ProfileItems,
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
            if let Some(command) = menu_command(event.id().as_ref()) {
                let _ = sender.unbounded_send(command);
            }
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
            .with_menu(Box::new(menu.clone()))
            .build()
            .map_err(|error| error.to_string())?;
        Ok(Self {
            icon,
            menu,
            profiles: ProfileItems::default(),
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

    /// Keeps the profile entries in step with the device's profiles.
    pub fn set_profiles(&mut self, profiles: ProfileMenu) {
        self.profiles.show(&self.menu, profiles);
    }
}

/// Whether a tray icon is up: on Linux only when a panel shows StatusNotifierItems.
pub fn tray_shown() -> bool {
    TRAY_SHOWN.load(std::sync::atomic::Ordering::Relaxed)
}

static TRAY_SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The tray icon on Linux: a StatusNotifierItem, which KDE shows and GNOME with the AppIndicator
/// extension (Ubuntu's default). A click shows Keycove, the menu offers the profiles (when there
/// are several), open, lock and quit.
#[cfg(all(unix, not(target_os = "macos")))]
pub struct Tray {
    handle: ksni::blocking::Handle<Indicator>,
    language: Lang,
    unlocked: Option<bool>,
    app_icon: &'static str,
    profiles: ProfileMenu,
}

#[cfg(all(unix, not(target_os = "macos")))]
struct Indicator {
    sender: UnboundedSender<Command>,
    unlocked: bool,
    icon: Vec<ksni::Icon>,
    labels: [String; 3],
    tooltip: String,
    profiles: ProfileMenu,
}

#[cfg(all(unix, not(target_os = "macos")))]
impl Indicator {
    fn send(&self, command: Command) {
        // On Wayland only a token from the tray host lets the window come to the front.
        if matches!(command, Command::Show | Command::SwitchProfile(_)) {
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
        let mut items: Vec<ksni::MenuItem<Self>> = Vec::new();
        if !self.profiles.list.is_empty() {
            use ksni::menu::{RadioGroup, RadioItem};
            let selected = self.profiles.list.iter().position(|(id, _)| *id == self.profiles.active).unwrap_or(0);
            items.push(
                RadioGroup {
                    selected,
                    select: Box::new(|this: &mut Self, index: usize| {
                        if let Some((id, _)) = this.profiles.list.get(index) {
                            let id = id.clone();
                            this.send(Command::SwitchProfile(id));
                        }
                    }),
                    options: self
                        .profiles
                        .list
                        .iter()
                        // A single "_" would mark an access key: "__" shows one.
                        .map(|(_, name)| RadioItem {
                            label: name.replace('_', "__"),
                            ..Default::default()
                        })
                        .collect(),
                }
                .into(),
            );
            items.push(ksni::MenuItem::Separator);
        }
        items.extend([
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
        ]);
        items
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
            profiles: ProfileMenu::default(),
        };
        // No panel shows tray icons (GNOME without the extension): no tray, closing quits.
        let handle = indicator.spawn().map_err(|error| error.to_string())?;
        TRAY_SHOWN.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(Self {
            handle,
            language: current(),
            unlocked: None,
            app_icon: crate::app_icon::current().id,
            profiles: ProfileMenu::default(),
        })
    }

    /// Keeps the profile entries in step with the device's profiles.
    pub fn set_profiles(&mut self, profiles: ProfileMenu) {
        if self.profiles == profiles {
            return;
        }
        self.profiles = profiles.clone();
        self.handle.update(|indicator| indicator.profiles = profiles);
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
