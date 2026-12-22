// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! The problem log (`keycove_log`) and the report the user can email. Nothing is sent by itself.

use crate::store;
use keycove_i18n::t;

const EMAIL: &str = "keycove@xacnio.dev";
const SUBJECT: &str = "Keycove problem report";
/// Windows refuses to open links past about 2,000 characters.
const LINK_LIMIT: usize = 1900;

pub fn start() {
    keycove_log::start(store::app_dir().join("problems.log"), env!("CARGO_PKG_VERSION"));
}

/// The console gets the whole text, the log only the error numbers in it.
#[track_caller]
pub fn note(area: &str, event: &str, error: impl std::fmt::Display) {
    let text = error.to_string();
    eprintln!("keycove: {area}: {event}: {text}");
    keycove_log::problem(area, event, &keycove_log::code_in(&text));
}

/// Skips what is no fault of the app, like a wrong password.
#[track_caller]
pub fn note_vault(area: &str, event: &str, error: &keycove_core::Error) {
    if let Some(code) = error.problem_code() {
        keycove_log::problem(area, event, &code);
    }
}

/// The app and the system, in English for the developer. Nothing about the vault or its owner.
fn facts() -> Vec<String> {
    let source = match crate::update::managed_by() {
        Some("store") => "Microsoft Store",
        Some(_) => "development build",
        None => "download",
    };
    let sync = if crate::cloud::is_connected(&store::profile_dir()) { "on" } else { "off" };
    let mut facts = vec![
        format!("Keycove {} for desktop ({source}, {}, {})", env!("CARGO_PKG_VERSION"), env!("KEYCOVE_COMMIT"), env!("KEYCOVE_BUILT")),
        format!("System: {}", crate::platform::system_name()),
    ];
    facts.extend(system_details());
    facts.push(format!("Language: {}", keycove_i18n::current().code()));
    facts.push(format!("Sync: {sync}"));
    facts
}

/// `system_name` tells the version on Windows only.
#[cfg(windows)]
fn system_details() -> Option<String> {
    None
}

#[cfg(target_os = "macos")]
fn system_details() -> Option<String> {
    let plist = std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist").ok()?;
    let after = plist.split("<key>ProductVersion</key>").nth(1)?;
    let version = after.split("<string>").nth(1)?.split("</string>").next()?;
    Some(format!("Version: {version}"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn system_details() -> Option<String> {
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release.lines().find_map(|line| line.strip_prefix("PRETTY_NAME=")).unwrap_or("unknown").trim_matches('"');
    let variable = |name: &str| std::env::var(name).unwrap_or_else(|_| "unknown".to_owned());
    Some(format!("Version: {name}, {}, {}", variable("XDG_CURRENT_DESKTOP"), variable("XDG_SESSION_TYPE")))
}

fn prompt() -> &'static str {
    t("What happened? What were you doing just before it?")
}

/// Exactly what the email holds, for showing and copying.
pub fn text() -> String {
    keycove_log::report(prompt(), &facts(), &keycove_log::lines())
}

/// Opens the mail app. False when the log was too long for the link: the whole report is then on
/// the clipboard, and the email says so.
pub fn send(cx: &mut gpui::App) -> bool {
    let lines = keycove_log::lines();
    let note = t("(There’s more. The full report is on your clipboard: paste it here.)");
    let (link, whole) = keycove_log::mail_link_within(LINK_LIMIT, EMAIL, SUBJECT, prompt(), &facts(), &lines, note);
    if !whole {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text()));
    }
    cx.open_url(&link);
    whole
}
