//! Linking a standalone authenticator to its login (see `keycove_core::linking`), as on desktop.

use crate::{Item, KeycoveError, Result, item_of, parse_id, with_vault};
use keycove_core::linking;

/// An item `link_candidates` offers: a login for an authenticator, or the other way round.
#[derive(Debug, Clone, uniffi::Record)]
pub struct LinkCandidate {
    pub item: Item,
    /// A likely match (the service names agree): shown first, and marked.
    pub suggested: bool,
}

/// What item `id` can be linked with, best matches first. Empty for an item that can't be linked
/// (a login that already has a code, a card…).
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

/// Moves `authenticator`'s code into `login` and trashes the authenticator. Gives the login's title.
#[uniffi::export]
pub fn link_authenticator(login: String, authenticator: String) -> Result<String> {
    let login = parse_id(&login)?;
    let authenticator = parse_id(&authenticator)?;
    with_vault(|vault| linking::link(vault, login, authenticator).map_err(KeycoveError::Failed))
}
