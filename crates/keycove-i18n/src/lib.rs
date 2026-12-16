//! Keycove's languages. The code is written in English; every other language is a catalog.
//!
//! Every text shown to a person goes through [`t`] (a fixed text) or [`tr!`] (a text with values
//! in it). The English text is the key: in English it comes back as written, in another language
//! it is looked up in that language's catalog (Turkish: `src/tr/`). A text the catalog lacks
//! shows in English. Logs and other texts nobody translates are plain English.
//!
//! Adding a language: a variant in [`Lang`] (code, name, system match), a catalog module like
//! `tr`, and its arm in [`Lang::catalog`].
//!
//! ```ignore
//! use keycove_i18n::{t, tr};
//! div().child(t("Vault locked"));
//! let text = tr!("{what} copied · Clipboard clears in {seconds} sec", what, seconds);
//! let count = tr!("{n} {n|login|logins}", n = items.len()); // Turkish catalog: "{n} giriş"
//! ```

use std::collections::HashMap;
use std::fmt::{Display, Write};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

mod tr;

type Catalog = &'static [&'static [(&'static str, &'static str)]];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Lang {
    En,
    Tr,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::En, Lang::Tr];

    /// The code kept in the settings: "en", "tr".
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Tr => "tr",
        }
    }

    pub fn from_code(code: &str) -> Option<Lang> {
        Lang::ALL.into_iter().find(|lang| lang.code() == code)
    }

    /// The language's own name, the same in every language: "English", "Türkçe".
    pub fn name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Tr => "Türkçe",
        }
    }

    /// The system's display language when Keycove has it, English otherwise.
    pub fn system() -> Lang {
        let locale = sys_locale::get_locale().unwrap_or_default().to_lowercase();
        let code = locale.split(['-', '_']).next().unwrap_or_default();
        Lang::from_code(code).unwrap_or(Lang::En)
    }

    /// The translations, English text to this language. English has none: it is the source.
    fn catalog(self) -> Catalog {
        match self {
            Lang::En => &[],
            Lang::Tr => tr::ALL,
        }
    }

    /// The catalog as a map, built on first use.
    fn table(self) -> &'static HashMap<&'static str, &'static str> {
        static TABLES: [OnceLock<HashMap<&'static str, &'static str>>; Lang::ALL.len()] = [const { OnceLock::new() }; Lang::ALL.len()];
        TABLES[self as usize].get_or_init(|| self.catalog().iter().flat_map(|entries| entries.iter().copied()).collect())
    }

    /// `text` in this language; English when the catalog has no translation for it.
    pub fn translate(self, text: &'static str) -> &'static str {
        self.table().get(text).copied().unwrap_or(text)
    }
}

/// English until [`set`] says otherwise.
static CURRENT: AtomicU8 = AtomicU8::new(Lang::En as u8);

pub fn set(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

pub fn current() -> Lang {
    let code = CURRENT.load(Ordering::Relaxed);
    Lang::ALL.into_iter().find(|lang| *lang as u8 == code).unwrap_or(Lang::En)
}

/// A fixed text in the language in use.
pub fn t(text: &'static str) -> &'static str {
    current().translate(text)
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

/// A text with values, in the language in use: `tr!("{n} {n|item|items}", n = items.len())`, or with
/// variables of the same name, `tr!("Pair with {app}", app)`. Returns a `String`.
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
        assert_eq!(tr!("Pair with {app}", app), "Pair with Discord");
        assert_eq!(fill(Lang::Tr.translate("Pair with {app}"), &[("app", &app)]), "Discord ile eşleştir");
    }

    #[test]
    fn falls_back_to_english() {
        assert_eq!(Lang::Tr.translate("Vault locked"), "Kasa kilitli");
        assert_eq!(Lang::Tr.translate("A text nobody translated"), "A text nobody translated");
        assert_eq!(Lang::En.translate("Vault locked"), "Vault locked");
    }

    #[test]
    fn languages_by_code() {
        assert_eq!(Lang::from_code("en"), Some(Lang::En));
        assert_eq!(Lang::from_code("xx"), None);
        assert_eq!(current(), Lang::En);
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

    /// A catalog's entries as written in its source: lines of `("English", "Türkçe"),`.
    fn catalog(lang: Lang) -> Vec<(String, String)> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(lang.code());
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
        let source = r#"x.set("a"); div().child(t("Vault \"locked\"")); tr!("{n} items", n); keycove_i18n::t("Lock"); split("b")"#;
        let mut keys = keys_in(source);
        keys.sort();
        assert_eq!(keys, ["Lock", "Vault \\\"locked\\\"", "{n} items"]);
    }

    /// Every text in the code has Turkish. A missing one would show in English; this keeps the
    /// Turkish catalog complete.
    #[test]
    fn every_text_has_turkish() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = Vec::new();
        rust_files(&root.join("apps"), &mut files);
        rust_files(&root.join("crates"), &mut files);
        files.retain(|file| !file.components().any(|part| part.as_os_str() == "tr"));
        let catalog = catalog(Lang::Tr);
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
        assert!(missing.is_empty(), "{} texts without Turkish:\n{}", missing.len(), missing.join("\n"));
    }

    #[test]
    fn the_catalog_agrees_with_itself() {
        let catalog = catalog(Lang::Tr);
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
