//! The English catalog, split by area so several people can add to it at once.

mod app;
mod crates;
mod editor;
mod settings;
mod vault;

pub(crate) const ALL: [&[(&str, &str)]; 5] = [app::ENTRIES, crates::ENTRIES, editor::ENTRIES, settings::ENTRIES, vault::ENTRIES];
