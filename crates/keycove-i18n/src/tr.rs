//! The Turkish catalog, split by area so several people can add to it at once. Keys are the
//! English text exactly as written in the code.

mod app;
mod crates;
mod editor;
mod settings;
mod vault;

pub(crate) const ALL: &[&[(&str, &str)]] = &[app::ENTRIES, crates::ENTRIES, editor::ENTRIES, settings::ENTRIES, vault::ENTRIES];
