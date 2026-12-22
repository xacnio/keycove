// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! The email a report is sent as. The device part is always English: the developer reads it.

/// `prompt` asks what happened, in the user's language; `facts` are lines like `System: Windows 11`.
pub fn report(prompt: &str, facts: &[String], lines: &[String]) -> String {
    let mut text = format!("{prompt}\n\n\n\n--------\n{}\n", facts.join("\n"));
    if lines.is_empty() {
        text.push_str("\nProblems: none recorded\n");
    } else {
        text.push_str(&format!("\nProblems (UTC, last {}):\n{}\n", lines.len(), lines.join("\n")));
    }
    text
}

pub fn mail_link(to: &str, subject: &str, body: &str) -> String {
    format!("mailto:{to}?subject={}&body={}", encode(subject), encode(body))
}

/// The link with as many of the newest `lines` as keep it within `limit`, and whether all fit.
/// Windows drops a longer link. `note` goes under a shortened list.
pub fn mail_link_within(limit: usize, to: &str, subject: &str, prompt: &str, facts: &[String], lines: &[String], note: &str) -> (String, bool) {
    let whole = mail_link(to, subject, &report(prompt, facts, lines));
    if whole.len() <= limit {
        return (whole, true);
    }
    let mut link = String::new();
    for from in 1..=lines.len() {
        let body = format!("{}\n{note}\n", report(prompt, facts, &lines[from..]));
        link = mail_link(to, subject, &body);
        if link.len() <= limit {
            break;
        }
    }
    (link, false)
}

fn encode(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len() * 2);
    for byte in text.bytes() {
        match byte {
            b'\n' => encoded.push_str("%0D%0A"),
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => encoded.push(byte as char),
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_encoded() {
        assert_eq!(mail_link("a@b.c", "Ne oldu?", "x & y\nş"), "mailto:a@b.c?subject=Ne%20oldu%3F&body=x%20%26%20y%0D%0A%C5%9F");
    }

    #[test]
    fn a_long_log_keeps_its_newest_lines() {
        let facts = ["Keycove 1.2.3".to_owned()];
        let lines: Vec<String> = (0..100).map(|at| format!("2026-12-23T09:30:00Z 1.2.3 sync/round line-{at}")).collect();
        let (link, whole) = mail_link_within(1900, "a@b.c", "s", "What happened?", &facts, &lines, "Paste here");
        assert!(!whole && link.len() <= 1900 && link.contains("line-99") && !link.contains("line-0%") && link.contains("Paste%20here"));
        let (link, whole) = mail_link_within(1900, "a@b.c", "s", "What happened?", &facts, &lines[..2], "Paste here");
        assert!(whole && !link.contains("Paste"));
        assert!(report("?", &facts, &[]).contains("none recorded"));
    }
}
