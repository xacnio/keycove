// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! The problem log and the report made from it (`keycove_log`). Only sent by the user.

/// Call before [`crate::start`]. `path` is the log file; `version` marks each line.
#[uniffi::export]
pub fn start_problem_log(path: String, version: String) {
    keycove_log::start(path, &version);
}

/// `code`: an exception's class or an error's domain and number, never its message.
#[uniffi::export]
pub fn note_problem(area: String, event: String, code: String) {
    keycove_log::problem_outside(&area, &event, &code);
}

/// `frames`: class and method names, never the exception's message.
#[uniffi::export]
pub fn note_crash(area: String, frames: String) {
    keycove_log::crash(&area, &frames);
}

#[uniffi::export]
pub fn problem_count() -> u32 {
    keycove_log::lines().len() as u32
}

#[uniffi::export]
pub fn clear_problem_log() {
    keycove_log::clear();
}

/// The text of the email. `facts`: lines about the app and the device, in English.
#[uniffi::export]
pub fn problem_report(prompt: String, facts: Vec<String>) -> String {
    keycove_log::report(&prompt, &facts, &keycove_log::lines())
}

#[uniffi::export]
pub fn problem_mail_link(to: String, subject: String, body: String) -> String {
    keycove_log::mail_link(&to, &subject, &body)
}
