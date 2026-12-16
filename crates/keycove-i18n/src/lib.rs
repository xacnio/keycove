//! Keycove's languages: Turkish, which the code is written in, and English.
//!
//! Every text shown to a person goes through [`t`] (a fixed text) or [`tr!`] (a text with values
//! in it). The Turkish text is the key: in Turkish it comes back as written, in English it is
//! looked up in the catalog under `src/en/`. A text missing there shows in Turkish; the test at
//! the bottom finds every `t("…")` and `tr!("…")` in the workspace and fails on a missing one.
//!
//! ```ignore
//! use keycove_i18n::{t, tr};
//! div().child(t("Kasa kilitli"));
//! let text = tr!("{what} kopyalandı · {seconds} sn sonra panodan silinecek", what, seconds);
//! let count = tr!("{n} giriş", n = items.len()); // English catalog: "{n} {n|login|logins}"
//! ```

use std::collections::HashMap;
use std::fmt::{Display, Write};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

mod en;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Tr,
    En,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::Tr, Lang::En];

    /// The code kept in the settings: "tr", "en".
    pub fn code(self) -> &'static str {
        match self {
            Lang::Tr => "tr",
            Lang::En => "en",
        }
    }

    pub fn from_code(code: &str) -> Option<Lang> {
        Lang::ALL.into_iter().find(|lang| lang.code() == code)
    }

    /// The language's own name, the same in every language: "Türkçe", "English".
    pub fn name(self) -> &'static str {
        match self {
            Lang::Tr => "Türkçe",
            Lang::En => "English",
        }
    }

    /// The system's display language: Turkish for a Turkish system, English otherwise.
    pub fn system() -> Lang {
        match sys_locale::get_locale() {
            Some(locale) if locale.to_lowercase().starts_with("tr") => Lang::Tr,
            _ => Lang::En,
        }
    }
}

/// Turkish until [`set`] says otherwise, so tests see the texts as written.
static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

pub fn current() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::En,
        _ => Lang::Tr,
    }
}

fn english() -> &'static HashMap<&'static str, &'static str> {
    static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| en::ALL.iter().flat_map(|entries| entries.iter().copied()).collect())
}

/// A fixed text in the language in use.
pub fn t(text: &'static str) -> &'static str {
    match current() {
        Lang::Tr => text,
        Lang::En => english().get(text).copied().unwrap_or(text),
    }
}

/// Puts values into a translated text: `{name}` becomes the value of `name`, and
/// `{name|one|other}` picks by whether the value is 1 (for English plurals). `{{` and `}}` are
/// braces. A name with no value stays as written. Used by [`tr!`].
pub fn fill(template: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(at) = rest.find(['{', '}']) {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push_str(&tail[..1]);
            rest = &tail[2..];
            continue;
        }
        let Some(end) = tail.find('}').filter(|_| tail.starts_with('{')) else {
            out.push_str(&tail[..1]);
            rest = &tail[1..];
            continue;
        };
        let inner = &tail[1..end];
        let mut parts = inner.split('|');
        let name = parts.next().unwrap_or_default();
        match values.iter().find(|(key, _)| *key == name) {
            Some((_, value)) => {
                let shown = value.to_string();
                match (parts.next(), parts.next()) {
                    (Some(one), Some(other)) => out.push_str(if shown.trim() == "1" { one } else { other }),
                    _ => out.push_str(&shown),
                }
            }
            None => {
                let _ = write!(out, "{{{inner}}}");
            }
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

/// A text with values, in the language in use: `tr!("{n} öğe", n = items.len())`, or with
/// variables of the same name, `tr!("{app} ile eşleştir", app)`. Returns a `String`.
#[macro_export]
macro_rules! tr {
    ($text:literal $(,)?) => {
        $crate::t($text).to_owned()
    };
    ($text:literal, $($name:ident $(= $value:expr)?),+ $(,)?) => {
        $crate::fill(
            $crate::t($text),
            &[$((stringify!($name), &$crate::__tr_value!($name $(= $value)?) as &dyn ::std::fmt::Display)),+],
        )
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tr_value {
    ($name:ident) => {
        $name
    };
    ($name:ident = $value:expr) => {
        $value
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn fills_values_and_plurals() {
        let n = 3;
        assert_eq!(fill("{n} {n|item|items}", &[("n", &n)]), "3 items");
        assert_eq!(fill("{n} {n|item|items}", &[("n", &1)]), "1 item");
        assert_eq!(fill("{{x}} {missing} {a}", &[("a", &"b")]), "{x} {missing} b");
        let app = "Discord";
        assert_eq!(tr!("{app} ile eşleştir", app), "Discord ile eşleştir");
        assert_eq!(tr!("{n} öğe", n = 2 + 2), "4 öğe");
    }

    #[test]
    fn languages_by_code() {
        assert_eq!(Lang::from_code("en"), Some(Lang::En));
        assert_eq!(Lang::from_code("xx"), None);
        assert_eq!(current(), Lang::Tr);
    }

    /// The body of the string literal `rest` starts in (after its opening quote), as written.
    fn literal(rest: &str) -> String {
        let mut body = String::new();
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    body.push(c);
                    body.extend(chars.next());
                }
                '"' => break,
                _ => body.push(c),
            }
        }
        body
    }

    /// The texts given to `t(` and `tr!(` in a source file, as written.
    fn keys_in(source: &str) -> Vec<String> {
        let mut keys = Vec::new();
        for marker in ["t(\"", "tr!(\""] {
            for (at, _) in source.match_indices(marker) {
                let before = &source[..at];
                let ours = match before.chars().next_back() {
                    // `set("`, `split("`… are other functions.
                    Some(c) if c.is_alphanumeric() || c == '_' => false,
                    Some(':') => before.ends_with("i18n::"),
                    _ => true,
                };
                if ours {
                    keys.push(literal(&source[at + marker.len()..]));
                }
            }
        }
        keys
    }

    fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if !matches!(path.file_name().and_then(|name| name.to_str()), Some("target" | "vendor")) {
                    rust_files(&path, out);
                }
            } else if path.extension().is_some_and(|ext| ext == "rs") && !path.ends_with("keycove-i18n/src/lib.rs") {
                out.push(path);
            }
        }
    }

    /// The catalog's entries as written in its source: lines of `("Türkçe", "English"),`.
    fn catalog() -> Vec<(String, String)> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/en");
        let mut entries = Vec::new();
        for file in std::fs::read_dir(&dir).unwrap().flatten() {
            let source = std::fs::read_to_string(file.path()).unwrap();
            for line in source.lines().map(str::trim) {
                let Some(rest) = line.strip_prefix("(\"") else {
                    continue;
                };
                let key = literal(rest);
                let after = &rest[key.len() + 1..];
                if let Some(at) = after.find('"') {
                    entries.push((key, literal(&after[at + 1..])));
                }
            }
        }
        entries
    }

    #[test]
    fn finds_the_texts_in_source() {
        let source = r#"x.set("a"); div().child(t("Kasa \"kilitli\"")); tr!("{n} öğe", n); keycove_i18n::t("Kilit"); split("b")"#;
        let mut keys = keys_in(source);
        keys.sort();
        assert_eq!(keys, ["Kasa \\\"kilitli\\\"", "Kilit", "{n} öğe"]);
    }

    #[test]
    fn every_text_has_english() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = Vec::new();
        rust_files(&root.join("apps"), &mut files);
        rust_files(&root.join("crates"), &mut files);
        files.retain(|file| !file.components().any(|part| part.as_os_str() == "en"));
        let catalog = catalog();
        let mut missing = Vec::new();
        for file in files {
            let source = std::fs::read_to_string(&file).unwrap();
            for key in keys_in(&source) {
                if !catalog.iter().any(|(known, _)| *known == key) {
                    missing.push(format!("{}: {key}", file.display()));
                }
            }
        }
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "{} texts without English:\n{}", missing.len(), missing.join("\n"));
    }

    #[test]
    fn the_catalog_agrees_with_itself() {
        let catalog = catalog();
        let mut conflicts = Vec::new();
        for (index, (key, value)) in catalog.iter().enumerate() {
            if let Some((_, other)) = catalog[..index].iter().find(|(known, _)| known == key)
                && other != value
            {
                conflicts.push(format!("{key}: \"{other}\" / \"{value}\""));
            }
        }
        assert!(conflicts.is_empty(), "keys translated two ways:\n{}", conflicts.join("\n"));
    }
}
