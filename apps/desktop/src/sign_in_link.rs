// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! iCloud sign-in comes back as Apple's `cloudkit-icloud.dev.xacnio.keycove://` link. Windows and
//! Linux start a new Keycove with it, which hands it to the running copy over a channel only this
//! user can open and only this program may use, then exits. macOS gives the link to the running app.

use crate::shell::Command;
use futures::channel::mpsc::UnboundedSender;
use keycove_drive::cloudkit;

/// The sign-in link this copy was started with.
pub fn from_arguments() -> Option<String> {
    std::env::args_os().skip(1).filter_map(|argument| argument.into_string().ok()).find(|argument| cloudkit::is_redirect(argument))
}

/// The link holds a token until Apple renews it, and every user can read a process's arguments:
/// blanks them. Call once the arguments aren't needed any more. The browser's own `xdg-open` still
/// shows the link for a moment.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn hide_arguments() {
    let Ok(stat) = std::fs::read_to_string("/proc/self/stat") else { return };
    // Fields after the parenthesised name; arg_start and arg_end are the 48th and 49th of all.
    let Some((_, rest)) = stat.rsplit_once(')') else { return };
    let mut fields = rest.split_ascii_whitespace().skip(45).map(|field| field.parse::<usize>().unwrap_or(0));
    let (Some(start), Some(end)) = (fields.next(), fields.next()) else { return };
    if start == 0 || end <= start || end - start > 1 << 20 {
        return;
    }
    // SAFETY: the kernel's own bounds of this process's argument strings, on its writable stack; no
    // other thread runs yet and nothing reads them afterwards.
    unsafe { std::ptr::write_bytes(start as *mut u8, 0, end - start) };
}

/// Gives the link to a sign-in waiting in this app; shows the window when one took it.
pub fn deliver(link: &str, sender: &UnboundedSender<Command>) {
    if cloudkit::deliver(link) {
        let _ = sender.unbounded_send(Command::Show);
    }
}

/// Debug builds stay apart from an installed copy.
#[cfg(not(target_os = "macos"))]
fn channel() -> std::io::Result<String> {
    let build = if cfg!(debug_assertions) { "-dev" } else { "" };
    #[cfg(windows)]
    return Ok(format!(r"\\.\pipe\keycove-signin-{}{build}", keycove_bridge::pipe::user_sid()?));
    #[cfg(unix)]
    {
        let path = keycove_bridge::pipe::socket_path()?.with_file_name(format!("signin{build}.sock"));
        path.into_os_string().into_string().map_err(|_| std::io::Error::other("socket path"))
    }
}

/// Hands the link to the running copy. Nothing waits for it when none is running.
#[cfg(not(target_os = "macos"))]
pub fn forward(link: &str) {
    #[cfg(windows)]
    // SAFETY: no preconditions. The browser just started this copy, so the window may come forward.
    let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(windows::Win32::UI::WindowsAndMessaging::ASFW_ANY) };
    let Ok(name) = channel() else {
        return;
    };
    if let Ok(mut stream) = keycove_bridge::pipe::connect_named(&name) {
        let _ = keycove_bridge::write_frame(&mut stream, link.as_bytes());
    }
}

/// Takes links forwarded by [`forward`] for the life of the process.
#[cfg(not(target_os = "macos"))]
pub fn listen(sender: UnboundedSender<Command>) {
    use keycove_bridge::pipe::{Server, is_this_program};
    let Ok(mut server) = channel().and_then(Server::named) else {
        return;
    };
    let _ = std::thread::Builder::new().name("keycove-sign-in".into()).spawn(move || {
        loop {
            let (mut stream, client) = match server.accept_any() {
                Ok(connection) => connection,
                // Another program holds the name.
                Err(_) if !server.owns_name() => return,
                Err(_) => {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    continue;
                }
            };
            if !is_this_program(&client) {
                continue;
            }
            if let Ok(Some(frame)) = keycove_bridge::read_frame(&mut stream)
                && let Ok(link) = std::str::from_utf8(&frame)
            {
                deliver(link, &sender);
            }
        }
    });
}

/// Makes this copy the one the browser opens for the sign-in link. Called as a sign-in starts, so
/// the copy signing in, installed or a development build, gets the link.
pub fn register() -> Result<(), String> {
    #[cfg(windows)]
    {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let key = format!(r"Software\Classes\{}", cloudkit::SCHEME);
        crate::platform::set_registry_value(&key, "", "URL:Keycove iCloud sign-in")?;
        crate::platform::set_registry_value(&key, "URL Protocol", "")?;
        crate::platform::set_registry_default(&format!(r"{key}\shell\open\command"), &format!("\"{}\" \"%1\"", exe.display()))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let exe = exe.to_str().ok_or("app path")?;
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from).ok_or("home folder")?;
        let data = std::env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from).filter(|dir| dir.is_absolute());
        let dir = data.unwrap_or_else(|| home.join(".local/share")).join("applications");
        const FILE: &str = "keycove-icloud-sign-in.desktop";
        // Exec key quoting: escape backslashes, quotes, dollars and backticks.
        let quoted: String = exe.chars().flat_map(|c| if matches!(c, '"' | '`' | '$' | '\\') { vec!['\\', c] } else { vec![c] }).collect();
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=Keycove\nExec=\"{quoted}\" %u\nNoDisplay=true\nMimeType=x-scheme-handler/{};\n",
            cloudkit::SCHEME
        );
        std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        std::fs::write(dir.join(FILE), entry).map_err(|error| error.to_string())?;
        let _ = std::process::Command::new("xdg-mime")
            .args(["default", FILE, &format!("x-scheme-handler/{}", cloudkit::SCHEME)])
            .status();
    }
    Ok(())
}
