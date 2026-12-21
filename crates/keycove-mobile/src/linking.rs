// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Links a standalone authenticator to its login (`keycove_core::linking`).

use crate::{Item, KeycoveError, Result, item_of, parse_id, with_vault};
use keycove_core::linking;

/// A login for an authenticator, or the other way round.
#[derive(Debug, Clone, uniffi::Record)]
pub struct LinkCandidate {
    pub item: Item,
    /// Service names agree: shown first and marked.
    pub suggested: bool,
}

/// Link candidates for item `id`, best first. Empty when it can't be linked (a login with a code…).
#[uniffi::export]
pub fn link_candidates(id: String) -> Result<Vec<LinkCandidate>> {
    let id = parse_id(&id)?;
    with_vault(|vault| {
        Ok(linking::candidates(vault, id)
            .into_iter()
            .filter_map(|(other, score)| {
                let entry = vault.entry(other)?;
                Some(LinkCandidate { item: item_of(other, &entry.overview), suggested: score >= linking::SUGGESTED })
            })
            .collect())
    })
}

/// Moves the authenticator's code into `login` and trashes the authenticator. Returns the title.
#[uniffi::export]
pub fn link_authenticator(login: String, authenticator: String) -> Result<String> {
    let login = parse_id(&login)?;
    let authenticator = parse_id(&authenticator)?;
    with_vault(|vault| linking::link(vault, login, authenticator).map_err(KeycoveError::Failed))
}
