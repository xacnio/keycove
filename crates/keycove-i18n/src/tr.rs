//! The Turkish catalog, split by area so several people can add to it at once. Keys are the
//! English text exactly as written in the code.

mod analysis;
mod app;
mod crates;
mod editor;
mod notify;
mod settings;
mod vault;

pub(crate) const ALL: &[&[(&str, &str)]] = &[analysis::ENTRIES, app::ENTRIES, crates::ENTRIES, editor::ENTRIES, notify::ENTRIES, settings::ENTRIES, vault::ENTRIES];
