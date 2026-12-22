// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Turkish catalog, split by area. Keys are the English text exactly as written in code.

mod analysis;
mod app;
mod crates;
mod editor;
mod notify;
mod onboarding;
mod settings;
mod vault;

pub(crate) const ALL: &[&[(&str, &str)]] = &[analysis::ENTRIES, app::ENTRIES, crates::ENTRIES, editor::ENTRIES, notify::ENTRIES, onboarding::ENTRIES, settings::ENTRIES, vault::ENTRIES];
