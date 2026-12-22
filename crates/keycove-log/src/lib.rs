// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! The problem log behind "Report a problem". It stays on the device until the user sends it.
//!
//! Only failures are written, as fixed event names and error codes. Error *texts* never are: they can
//! hold a file name, an address or an account. [`code_in`] takes just the numbers out of one.

mod report;
mod time;

pub use report::{mail_link, mail_link_within, report};

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, Once};
use std::time::{Duration, Instant};

const KEEP_LINES: usize = 200;
const KEEP_SECONDS: i64 = 14 * 24 * 60 * 60;
/// Trimmed while running once it grows past this.
const MAX_BYTES: u64 = 64 * 1024;
/// The same problem again within this is not written again (sync retries, a missing service).
const QUIET: Duration = Duration::from_secs(10 * 60);
const MAX_CODE: usize = 120;
const MAX_CRASH: usize = 1500;

struct Log {
    path: PathBuf,
    version: String,
    recent: HashMap<String, Instant>,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);

fn log() -> MutexGuard<'static, Option<Log>> {
    LOG.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Until this is called nothing is written. Also records where a panic happened (never its message).
pub fn start(path: impl Into<PathBuf>, version: &str) {
    let path = path.into();
    trim(&path);
    *log() = Some(Log { path, version: clean(version, 40), recent: HashMap::new() });
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let place = info.location().map(|at| place(at.file(), at.line())).unwrap_or_default();
            // A panic while the log is held must not wait for it.
            if let Ok(mut log) = LOG.try_lock() {
                write(log.as_mut(), "app", "panic", "", &place);
            }
            previous(info);
        }));
    });
}

/// `code`: a number or name from [`code_in`] or an error's own code. The caller's place is added.
#[track_caller]
pub fn problem(area: &str, event: &str, code: &str) {
    let at = std::panic::Location::caller();
    write(log().as_mut(), area, event, &clean(code, MAX_CODE), &place(at.file(), at.line()));
}

/// A problem noticed by the Kotlin or Swift side, which names its own place in `code`.
pub fn problem_outside(area: &str, event: &str, code: &str) {
    write(log().as_mut(), area, event, &clean(code, MAX_CODE), "");
}

/// Class and method names of a crash, without its message.
pub fn crash(area: &str, frames: &str) {
    write(log().as_mut(), area, "crash", &clean(frames, MAX_CRASH), "");
}

/// Oldest first.
pub fn lines() -> Vec<String> {
    log().as_ref().map(|log| read(&log.path)).unwrap_or_default()
}

pub fn clear() {
    if let Some(log) = log().as_mut() {
        log.recent.clear();
        let _ = std::fs::remove_file(&log.path);
    }
}

fn write(log: Option<&mut Log>, area: &str, event: &str, code: &str, place: &str) {
    let Some(log) = log else {
        return;
    };
    let mut what = format!("{}/{}", clean(area, 24), clean(event, 40));
    for part in [code, place] {
        if !part.is_empty() {
            what.push(' ');
            what.push_str(part);
        }
    }
    let now = Instant::now();
    log.recent.retain(|_, at| now.duration_since(*at) < QUIET);
    if log.recent.contains_key(&what) {
        return;
    }
    let line = format!("{} {} {what}\n", time::text(time::now()), log.version);
    log.recent.insert(what, now);
    if std::fs::metadata(&log.path).is_ok_and(|file| file.len() > MAX_BYTES) {
        trim(&log.path);
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    // One write per line: the phone's app and its extensions share the file.
    let _ = options.open(&log.path).and_then(|mut file| file.write_all(line.as_bytes()));
}

fn read(path: &Path) -> Vec<String> {
    let bytes = std::fs::read(path).unwrap_or_default();
    let oldest = time::now() - KEEP_SECONDS;
    let mut lines: Vec<String> = String::from_utf8_lossy(&bytes)
        .lines()
        .filter(|line| line.split(' ').next().and_then(time::parse).is_some_and(|at| at >= oldest))
        .map(str::to_owned)
        .collect();
    lines.drain(..lines.len().saturating_sub(KEEP_LINES));
    lines
}

fn trim(path: &Path) {
    let Ok(before) = std::fs::read(path) else {
        return;
    };
    let mut kept = read(path).join("\n");
    if kept.is_empty() {
        let _ = std::fs::remove_file(path);
        return;
    }
    kept.push('\n');
    if kept.as_bytes() != before {
        let _ = std::fs::write(path, kept);
    }
}

/// Names and numbers only. Anything that looks like an address or an account is dropped whole.
fn clean(text: &str, max: usize) -> String {
    if text.contains('@') || text.contains("://") || text.contains('\\') {
        return "redacted".to_owned();
    }
    let mut clean = String::new();
    for letter in text.trim().chars() {
        let kept = letter.is_ascii_alphanumeric() || "._:$,<>()+-".contains(letter);
        match kept {
            true => clean.push(letter),
            false if clean.ends_with('_') => {}
            false => clean.push('_'),
        }
        if clean.len() >= max {
            break;
        }
    }
    clean
}

/// `src/engine.rs:42`, with the crate's folder and without the build machine's path before it.
fn place(file: &str, line: u32) -> String {
    let parts: Vec<&str> = file.split(['/', '\\']).collect();
    let from = parts.iter().rposition(|part| *part == "src").map_or(parts.len().saturating_sub(1), |at| at.saturating_sub(1));
    format!("{}:{line}", parts[from..].join("/"))
}

/// The error numbers in an error's text (`os error 5`, `0x80070005`), or nothing.
pub fn code_in(text: &str) -> String {
    let mut codes = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("os error ") {
        rest = &rest[at + "os error ".len()..];
        let digits: String = rest.chars().take_while(|letter| letter.is_ascii_digit() || *letter == '-').take(11).collect();
        if !digits.is_empty() {
            codes.push(format!("os-{digits}"));
        }
    }
    let mut rest = text;
    while let Some(at) = rest.find("0x") {
        rest = &rest[at + 2..];
        let digits: String = rest.chars().take_while(char::is_ascii_hexdigit).collect();
        // Windows error codes; anything longer could be a key or an id.
        if digits.len() == 8 {
            codes.push(format!("0x{digits}"));
        }
    }
    codes.truncate(3);
    codes.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_gives_only_its_codes() {
        assert_eq!(code_in("C:\\Users\\Ada\\vault.keycove: Access is denied. (os error 5)"), "os-5");
        assert_eq!(code_in("failed (0x80070005) for ada@example.com"), "0x80070005");
        assert_eq!(code_in("key 0x0123456789abcdef0123"), "");
        assert_eq!(code_in("Erişim engellendi: https://bank.example"), "");
    }

    #[test]
    fn accounts_and_addresses_are_dropped() {
        for text in ["ada@example.com", "https://bank.example/login", "C:\\Users\\Ada"] {
            assert_eq!(clean(text, 80), "redacted");
        }
        assert_eq!(clean("NSURLErrorDomain:-1009", 80), "NSURLErrorDomain:-1009");
        assert_eq!(clean("two  words\nmore", 80), "two_words_more");
        assert_eq!(clean(&"a".repeat(500), 80).len(), 80);
    }

    #[test]
    fn places_leave_the_build_machine_out() {
        assert_eq!(place(r"C:\Users\ada\.cargo\registry\src\index\gpui-0.2.2\src\window.rs", 7), "gpui-0.2.2/src/window.rs:7");
        assert_eq!(place("crates/keycove-sync/src/report.rs", 75), "keycove-sync/src/report.rs:75");
        assert_eq!(place(r"apps\desktop\src\vault_view\support.rs", 3), "desktop/src/vault_view/support.rs:3");
        assert_eq!(place("build.rs", 1), "build.rs:1");
    }

    /// One test for everything that needs the process-wide log.
    #[test]
    fn keeps_problems_and_panics() {
        let path = std::env::temp_dir().join(format!("keycove-log-{}.log", std::process::id()));
        let old = time::text(time::now() - KEEP_SECONDS - 60);
        let recent = time::text(time::now() - 60);
        std::fs::write(&path, format!("{old} 1.0.0 sync/round gone\nnot a line\n{recent} 1.0.0 sync/round kept\n")).unwrap();

        start(&path, "1.2.3");
        assert_eq!(lines(), [format!("{recent} 1.0.0 sync/round kept")]);

        for _ in 0..3 {
            problem("sync", "round", "google-403");
        }
        problem_outside("autofill", "fill", "java.lang.IllegalStateException");
        let kept = lines();
        assert_eq!(kept.len(), 3, "a repeat is written once: {kept:?}");
        assert!(kept[1].contains(" 1.2.3 sync/round google-403 keycove-log/src/lib.rs:"));
        assert!(kept[2].ends_with(" 1.2.3 autofill/fill java.lang.IllegalStateException"));

        let secret = "hunter2";
        let _ = std::thread::spawn(move || panic!("password {secret}")).join();
        let last = lines().pop().unwrap();
        assert!(last.contains("app/panic keycove-log/src/lib.rs:") && !last.contains(secret), "{last}");

        for at in 0..KEEP_LINES + 20 {
            problem("test", "many", &at.to_string());
        }
        assert_eq!(lines().len(), KEEP_LINES);
        clear();
        assert!(lines().is_empty() && !path.exists());
    }
}
