//! Renewal reminders as system notifications.
//!
//! The open vault works out when its reminders fall due (`keycove_core::organize::renewal_schedule`)
//! and hands the alerts here; each one replaces every alert handed over before. An alert carries a
//! count and generic words only, never an item's title, username or site, so nothing of the vault
//! leaves it.
//!
//! - Windows: scheduled toasts. Windows shows them at their time even when Keycove is closed;
//!   clicking one starts Keycove (or reaches the running copy) through the `keycove:` link, which
//!   opens the reminders' list.
//! - Linux: a notification over D-Bus while Keycove runs (the tray too). The alerts are kept in a
//!   small file, so a start at sign-in still shows them before the vault is opened.
//! - macOS: not yet.

use crate::shell::Command;
use futures::channel::mpsc::UnboundedSender;
use serde::{Deserialize, Serialize};

/// One notification and when to show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alert {
    pub at_ms: i64,
    pub title: String,
    pub body: String,
}

/// Whether this system shows the notifications.
pub const SUPPORTED: bool = cfg!(any(windows, all(unix, not(target_os = "macos"))));

/// Gets the notifications ready; `commands` hears when one is clicked.
pub fn start(commands: UnboundedSender<Command>) {
    imp::start(commands);
}

/// Replaces every renewal notification still to come with `alerts` (none: cancels them all).
pub fn replace(alerts: Vec<Alert>) {
    imp::replace(alerts);
}

/// The local clock's offset from UTC at `at_ms`, in minutes, east positive (Istanbul is 180).
pub fn utc_offset_minutes(at_ms: i64) -> i32 {
    offset::at(at_ms).unwrap_or(0)
}

/// `at_ms`, worked out with the offset in force now (`offset_now`), moved so it keeps its local
/// hour when daylight saving time has started or ended by then.
pub fn keep_local_hour(at_ms: i64, offset_now: i32) -> i64 {
    at_ms + i64::from(offset_now - utc_offset_minutes(at_ms)) * 60_000
}

/// How late a missed alert may still be shown (the computer was asleep or off at its time).
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
const LATE_MS: i64 = 12 * 60 * 60 * 1000;

/// Takes the alerts whose time has come out of `alerts` (sorted by time) and returns the one to
/// show: the latest, as its counts are the newest, unless it is too late to matter.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn take_due(alerts: &mut Vec<Alert>, now_ms: i64) -> Option<Alert> {
    let due = alerts.iter().take_while(|alert| alert.at_ms <= now_ms).count();
    alerts.drain(..due).last().filter(|alert| now_ms - alert.at_ms <= LATE_MS)
}

#[cfg(windows)]
mod offset {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime};

    /// From 1601 (Windows' epoch) to 1970, in milliseconds.
    pub(super) const EPOCH_MS: i64 = 11_644_473_600_000;

    pub(super) fn at(at_ms: i64) -> Option<i32> {
        let ticks = (at_ms + EPOCH_MS).checked_mul(10_000)?;
        let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
        let (mut utc, mut local, mut local_file) = (SYSTEMTIME::default(), SYSTEMTIME::default(), FILETIME::default());
        // SAFETY: every pointer is to a local that outlives the call. No zone given: the
        // system's, with its daylight saving rules for that date.
        unsafe {
            FileTimeToSystemTime(&file, &mut utc).ok()?;
            SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
            SystemTimeToFileTime(&local, &mut local_file).ok()?;
        }
        let local_ticks = (i64::from(local_file.dwHighDateTime) << 32) | i64::from(local_file.dwLowDateTime);
        i32::try_from((local_ticks - ticks) / 600_000_000).ok()
    }
}

#[cfg(unix)]
mod offset {
    pub(super) fn at(at_ms: i64) -> Option<i32> {
        let time = libc::time_t::try_from(at_ms.div_euclid(1000)).ok()?;
        // SAFETY: `tm` is plain data that localtime_r fills; both pointers outlive the call.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        if unsafe { libc::localtime_r(&time, &mut tm) }.is_null() {
            return None;
        }
        i32::try_from(tm.tm_gmtoff / 60).ok()
    }
}

#[cfg(not(any(windows, unix)))]
mod offset {
    pub(super) fn at(_: i64) -> Option<i32> {
        None
    }
}

/// Windows: toasts Windows itself shows at their time, Keycove running or not.
#[cfg(windows)]
mod imp {
    use super::{Alert, Command};
    use futures::channel::mpsc::UnboundedSender;
    use std::sync::OnceLock;
    use std::sync::mpsc::{Sender, channel};
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::DateTime;
    use windows::UI::Notifications::{ScheduledToastNotification, ToastNotificationManager};
    use windows::core::HSTRING;

    /// Every renewal toast is in this group, so a new schedule can take the old one away.
    const GROUP: &str = "renewal";

    /// The name Windows shows the toasts under. Development builds keep apart from an installed
    /// copy, as the single-instance lock does.
    pub(super) fn app_id() -> &'static str {
        if cfg!(debug_assertions) { "dev.xacnio.Keycove.Dev" } else { "dev.xacnio.Keycove" }
    }

    /// The link a click opens; it starts Keycove with `RENEWALS_ARGUMENT`.
    pub(super) fn scheme() -> &'static str {
        if cfg!(debug_assertions) { "keycove-dev" } else { "keycove" }
    }

    /// The worker that talks to Windows: registering takes a moment, and so does a schedule.
    static WORK: OnceLock<Sender<Vec<Alert>>> = OnceLock::new();

    pub fn start(_: UnboundedSender<Command>) {
        #[cfg(debug_assertions)]
        if crate::demo::isolated() {
            return;
        }
        let (sender, plans) = channel::<Vec<Alert>>();
        let started = std::thread::Builder::new().name("keycove-notify".into()).spawn(move || {
            while let Ok(mut alerts) = plans.recv() {
                // Only the newest schedule counts.
                while let Ok(newer) = plans.try_recv() {
                    alerts = newer;
                }
                // Turned off (or nothing due): nothing is registered for it, only taken away.
                let quiet = alerts.is_empty();
                if !quiet && let Err(error) = register() {
                    eprintln!("keycove: notifications not registered: {error}");
                }
                if let Err(error) = schedule(&alerts, keycove_core::now_ms())
                    && !quiet
                {
                    eprintln!("keycove: renewal notifications not scheduled: {error}");
                }
            }
        });
        if started.is_ok() {
            let _ = WORK.set(sender);
        }
    }

    pub fn replace(alerts: Vec<Alert>) {
        if let Some(work) = WORK.get() {
            let _ = work.send(alerts);
        }
    }

    /// The release is a plain folder, with no Start menu shortcut to name the app: the toasts'
    /// name and icon are registered for this user, and so is the link a click opens.
    fn register() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let icon = crate::store::app_dir().join("notification-icon.png");
        let picture = crate::tray_art::app_icon(64, false).ok_or("no app icon")?;
        let mut png = Vec::new();
        picture
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .map_err(|error| error.to_string())?;
        if std::fs::read(&icon).ok().as_deref() != Some(png.as_slice()) {
            std::fs::write(&icon, &png).map_err(|error| error.to_string())?;
        }
        let app = format!(r"Software\Classes\AppUserModelId\{}", app_id());
        set_string(&app, Some("DisplayName"), "Keycove")?;
        set_string(&app, Some("IconUri"), &icon.display().to_string())?;
        let link = format!(r"Software\Classes\{}", scheme());
        set_string(&link, None, "URL:Keycove")?;
        set_string(&link, Some("URL Protocol"), "")?;
        // The link's address is left out: whatever it says, it only opens the reminders.
        let command = format!("\"{}\" {}", exe.display(), crate::shell::RENEWALS_ARGUMENT);
        set_string(&format!(r"{link}\shell\open\command"), None, &command)
    }

    /// A string value under HKEY_CURRENT_USER (`name` none: the key's default value).
    fn set_string(key: &str, name: Option<&str>, value: &str) -> Result<(), String> {
        use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
        use windows::core::PCWSTR;
        let key = HSTRING::from(key);
        let name = name.map(HSTRING::from);
        let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
        // SAFETY: the buffer and its byte length describe the same NUL-terminated string; the
        // names outlive the call.
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &key,
                name.as_ref().map_or(PCWSTR::null(), |name| PCWSTR(name.as_ptr())),
                REG_SZ.0,
                Some(wide.as_ptr().cast()),
                (wide.len() * 2) as u32,
            )
        };
        status.ok().map_err(|error| error.message())
    }

    fn schedule(alerts: &[Alert], now_ms: i64) -> windows::core::Result<()> {
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app_id()))?;
        let group = HSTRING::from(GROUP);
        let pending = notifier.GetScheduledToastNotifications()?;
        for index in 0..pending.Size()? {
            let toast = pending.GetAt(index)?;
            if toast.Group()? == group {
                notifier.RemoveFromSchedule(&toast)?;
            }
        }
        // Windows refuses a time already past.
        for (index, alert) in alerts.iter().filter(|alert| alert.at_ms > now_ms + 5_000).enumerate() {
            let content = XmlDocument::new()?;
            content.LoadXml(&HSTRING::from(toast_xml(alert)))?;
            let at = DateTime { UniversalTime: (alert.at_ms + super::offset::EPOCH_MS) * 10_000 };
            let toast = ScheduledToastNotification::CreateScheduledToastNotification(&content, at)?;
            toast.SetGroup(&group)?;
            toast.SetTag(&HSTRING::from(format!("{GROUP}-{index}")))?;
            notifier.AddToSchedule(&toast)?;
        }
        Ok(())
    }

    /// The toast: the title and the count, and a click that opens the reminders' list.
    pub(super) fn toast_xml(alert: &Alert) -> String {
        format!(
            r#"<toast launch="{}:renewals" activationType="protocol"><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual></toast>"#,
            scheme(),
            escape(&alert.title),
            escape(&alert.body),
        )
    }

    fn escape(text: &str) -> String {
        text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_toast_holds_only_its_words() {
            let alert = Alert { at_ms: 0, title: "Renewal reminder".into(), body: "2 items <are> due & \"soon\"".into() };
            let xml = toast_xml(&alert);
            assert!(xml.contains("<text>2 items &lt;are&gt; due &amp; &quot;soon&quot;</text>"));
            assert!(xml.contains(r#"activationType="protocol""#));
            assert!(XmlDocument::new().unwrap().LoadXml(&HSTRING::from(xml)).is_ok());
        }

        /// Puts two toasts on Windows' schedule a year ahead under a test name, reads them back
        /// and takes them away again. Run by hand: it writes to this user's registry.
        #[test]
        #[ignore]
        fn windows_keeps_the_schedule() {
            let id = HSTRING::from("dev.xacnio.Keycove.Test");
            let key = r"Software\Classes\AppUserModelId\dev.xacnio.Keycove.Test";
            set_string(key, Some("DisplayName"), "Keycove test").unwrap();
            let notifier = ToastNotificationManager::CreateToastNotifierWithId(&id).unwrap();
            let year = keycove_core::now_ms() + 365 * 24 * 60 * 60 * 1000;
            let group = HSTRING::from(GROUP);
            for (index, at) in [year, year + 60_000].into_iter().enumerate() {
                let content = XmlDocument::new().unwrap();
                content.LoadXml(&HSTRING::from(toast_xml(&Alert { at_ms: at, title: "t".into(), body: "b".into() }))).unwrap();
                let toast = ScheduledToastNotification::CreateScheduledToastNotification(&content, DateTime { UniversalTime: (at + super::super::offset::EPOCH_MS) * 10_000 }).unwrap();
                toast.SetGroup(&group).unwrap();
                toast.SetTag(&HSTRING::from(format!("{GROUP}-{index}"))).unwrap();
                notifier.AddToSchedule(&toast).unwrap();
            }
            let pending = notifier.GetScheduledToastNotifications().unwrap();
            let ours: Vec<_> = (0..pending.Size().unwrap()).map(|index| pending.GetAt(index).unwrap()).filter(|toast| toast.Group().unwrap() == group).collect();
            assert_eq!(ours.len(), 2);
            for toast in &ours {
                notifier.RemoveFromSchedule(toast).unwrap();
            }
            assert_eq!(notifier.GetScheduledToastNotifications().unwrap().Size().unwrap(), 0);
            // SAFETY: a valid key name.
            unsafe {
                let _ = windows::Win32::System::Registry::RegDeleteTreeW(windows::Win32::System::Registry::HKEY_CURRENT_USER, &HSTRING::from(key));
            }
        }
    }
}

/// Linux: a timer in a thread of its own and a notification over D-Bus, while Keycove runs.
#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use super::{Alert, Command, take_due};
    use futures::channel::mpsc::UnboundedSender;
    use std::collections::HashMap;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
    use std::time::Duration;
    use zbus::blocking::{Connection, MessageIterator};
    use zbus::zvariant::Value;

    const SERVICE: &str = "org.freedesktop.Notifications";
    const PATH: &str = "/org/freedesktop/Notifications";
    /// Keycove's desktop entry, which names the notification and gives it its icon.
    const DESKTOP_ENTRY: &str = "keycove";

    static WORK: OnceLock<Sender<Vec<Alert>>> = OnceLock::new();
    /// The notification last shown, so a click on it (and only it) opens the reminders.
    static SHOWN: AtomicU32 = AtomicU32::new(0);

    /// Where the alerts still to come are kept: counts and generic words only.
    fn saved_path() -> std::path::PathBuf {
        crate::store::app_dir().join("renewal-alerts.json")
    }

    fn load() -> Vec<Alert> {
        std::fs::read(saved_path()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    fn save(alerts: &[Alert]) {
        if alerts.is_empty() {
            let _ = std::fs::remove_file(saved_path());
        } else if let Ok(json) = serde_json::to_vec(alerts) {
            let _ = crate::store::write_private(&saved_path(), &json);
        }
    }

    pub fn start(commands: UnboundedSender<Command>) {
        #[cfg(debug_assertions)]
        if crate::demo::isolated() {
            return;
        }
        let bus = match Connection::session() {
            Ok(bus) => bus,
            Err(error) => {
                eprintln!("keycove: no notifications: {error}");
                return;
            }
        };
        let clicks = bus.clone();
        let _ = std::thread::Builder::new().name("keycove-notify-clicks".into()).spawn(move || listen(&clicks, &commands));
        let (sender, plans) = channel::<Vec<Alert>>();
        let started = std::thread::Builder::new().name("keycove-notify".into()).spawn(move || {
            let mut alerts = load();
            loop {
                let now = keycove_core::now_ms();
                let before = alerts.len();
                if let Some(alert) = take_due(&mut alerts, now) {
                    show(&bus, &alert);
                }
                if alerts.len() != before {
                    save(&alerts);
                }
                // A minute at most: the clock is read again after a sleep of the computer.
                let wait = alerts.first().map_or(60_000, |alert| (alert.at_ms - now).clamp(0, 60_000));
                match plans.recv_timeout(Duration::from_millis(wait as u64)) {
                    Ok(newer) => alerts = newer,
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        });
        if started.is_ok() {
            let _ = WORK.set(sender);
        }
    }

    pub fn replace(mut alerts: Vec<Alert>) {
        alerts.sort_by_key(|alert| alert.at_ms);
        save(&alerts);
        if let Some(work) = WORK.get() {
            let _ = work.send(alerts);
        }
    }

    fn show(bus: &Connection, alert: &Alert) {
        let hints = HashMap::from([("desktop-entry", Value::from(DESKTOP_ENTRY)), ("category", Value::from("reminder"))]);
        // "default" is the click on the notification itself.
        let actions = vec!["default", keycove_i18n::t("Open Keycove")];
        let shown = bus
            .call_method(
                Some(SERVICE),
                PATH,
                Some(SERVICE),
                "Notify",
                &("Keycove", SHOWN.load(Ordering::Relaxed), DESKTOP_ENTRY, alert.title.as_str(), alert.body.as_str(), actions, hints, -1i32),
            )
            .and_then(|reply| reply.body().deserialize::<u32>());
        match shown {
            Ok(id) => SHOWN.store(id, Ordering::Relaxed),
            Err(error) => eprintln!("keycove: renewal notification not shown: {error}"),
        }
    }

    /// Waits for clicks on the notification last shown.
    fn listen(bus: &Connection, commands: &UnboundedSender<Command>) {
        let rule = match zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).interface(SERVICE).and_then(|rule| rule.path(PATH)) {
            Ok(rule) => rule.build(),
            Err(_) => return,
        };
        let Ok(messages) = MessageIterator::for_match_rule(rule, bus, Some(16)) else {
            return;
        };
        for message in messages.flatten() {
            let header = message.header();
            let member = header.member().map(|member| member.as_str().to_owned());
            let Ok((id, value)) = message.body().deserialize::<(u32, String)>() else {
                continue;
            };
            if id == 0 || id != SHOWN.load(Ordering::Relaxed) {
                continue;
            }
            match member.as_deref() {
                // Sent just before the click: on Wayland only it lets the window come forward.
                Some("ActivationToken") => gpui::set_activation_token(value),
                Some("ActionInvoked") if value == "default" => {
                    let _ = commands.unbounded_send(Command::Renewals);
                }
                _ => {}
            }
        }
    }
}

/// Elsewhere (macOS for now): no notifications.
#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
mod imp {
    use super::{Alert, Command};
    use futures::channel::mpsc::UnboundedSender;

    pub fn start(_: UnboundedSender<Command>) {}

    pub fn replace(_: Vec<Alert>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alert(at_ms: i64) -> Alert {
        Alert { at_ms, title: String::new(), body: at_ms.to_string() }
    }

    #[test]
    fn a_missed_alert_shows_once_and_only_the_newest() {
        let hour = 60 * 60 * 1000;
        let mut alerts = vec![alert(hour), alert(2 * hour), alert(30 * hour)];
        assert_eq!(take_due(&mut alerts, hour - 1), None);
        assert_eq!(take_due(&mut alerts, 3 * hour), Some(alert(2 * hour)));
        assert_eq!(alerts, [alert(30 * hour)]);
        assert_eq!(take_due(&mut alerts, 3 * hour), None);
        // Asleep past it by more than half a day: dropped without a word.
        assert_eq!(take_due(&mut alerts, 43 * hour), None);
        assert!(alerts.is_empty());
    }

    #[test]
    fn the_local_offset_is_whole_minutes_within_a_day() {
        let now = keycove_core::now_ms();
        let offset = utc_offset_minutes(now);
        assert!((-14 * 60..=14 * 60).contains(&offset));
        // Now is never moved: the offset now is the offset now.
        assert_eq!(keep_local_hour(now, offset), now);
    }
}
