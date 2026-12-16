//! Site icons for logins that have none: shared from another login on the same host, or, when
//! the person allows it, asked of the site itself (see `keycove_drive::favicon`).

use keycove_i18n::tr;
use super::VaultView;
use gpui::Context;
use keycove_core::ItemId;
use keycove_core::model::{ItemKind, Overview, host_of};
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct State {
    running: bool,
    /// Asked once more when the current round ends: logins arrived meanwhile.
    again: bool,
    /// Hosts that gave no usable icon; not asked again until Keycove restarts.
    failed: HashSet<String>,
    /// Sites still to ask in the current round.
    left: usize,
}

/// The host a login's icon belongs to: that of its first address.
fn icon_host(overview: &Overview) -> Option<String> {
    let host = host_of(overview.urls.first()?);
    (!host.is_empty()).then_some(host)
}

impl VaultView {
    /// Gives a login an icon that is already checked (from [`crate::site_icon`]), and with it
    /// every other login on the same host that has none. `replace` swaps the login's own icon
    /// too: the site may have a new one.
    pub(super) fn give_icon(&mut self, id: ItemId, icon: &str, replace: bool, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_mut() else { return };
        let Some(host) = vault.entry(id).and_then(|entry| icon_host(&entry.overview)) else { return };
        let targets: Vec<ItemId> = vault
            .entries()
            .iter()
            .filter(|entry| {
                let overview = &entry.overview;
                let current = overview.icon();
                let wanted = current.is_none() || (replace && entry.id == id);
                wanted
                    && current != Some(icon)
                    && overview.kind == ItemKind::Login
                    && !overview.trashed
                    && icon_host(overview).as_deref() == Some(host.as_str())
            })
            .map(|entry| entry.id)
            .collect();
        for target in targets {
            let _ = vault.edit_overview_quietly(target, |overview| overview.set_icon(Some(icon)));
        }
        cx.notify();
    }

    /// A login saved without an icon takes the one another login on its host already has.
    pub(super) fn borrow_icon(&mut self, id: ItemId, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_ref() else { return };
        let Some(entry) = vault.entry(id) else { return };
        if entry.overview.kind != ItemKind::Login || entry.overview.icon().is_some() {
            return;
        }
        let Some(host) = icon_host(&entry.overview) else { return };
        let shared = vault.entries().iter().find_map(|other| {
            (other.overview.kind == ItemKind::Login && icon_host(&other.overview).as_deref() == Some(host.as_str()))
                .then(|| other.overview.icon().map(str::to_owned))
                .flatten()
        });
        if let Some(icon) = shared {
            self.give_icon(id, &icon, false, cx);
        }
    }

    /// With the setting on, asks each site whose logins have no icon for one, one site at a
    /// time in the background.
    pub(super) fn fetch_missing_icons(&mut self, cx: &mut Context<Self>) {
        if !self.settings.fetch_icons {
            return;
        }
        if self.site_icons.running {
            self.site_icons.again = true;
            return;
        }
        let Some(vault) = self.vault.as_ref() else { return };
        let mut sites: Vec<(String, String)> = Vec::new();
        for entry in vault.entries() {
            let overview = &entry.overview;
            if overview.kind != ItemKind::Login || overview.trashed || overview.icon().is_some() {
                continue;
            }
            let Some(saved) = overview.urls.first() else { continue };
            // Addresses saved without a scheme are asked over https; plain http ones not at all.
            let url = if saved.contains("://") { saved.clone() } else { format!("https://{saved}") };
            let Some(host) = icon_host(overview) else { continue };
            if !url.starts_with("https://") || self.site_icons.failed.contains(&host) || sites.iter().any(|(known, _)| *known == host) {
                continue;
            }
            sites.push((host, url));
        }
        if sites.is_empty() {
            return;
        }
        self.site_icons.running = true;
        self.site_icons.left = sites.len();
        cx.spawn(async move |this, cx| {
            for (host, url) in sites {
                let allowed = this.update(cx, |view, _| view.settings.fetch_icons && view.vault.is_some()).unwrap_or(false);
                if !allowed {
                    break;
                }
                let icon = cx
                    .background_executor()
                    .spawn(async move { keycove_drive::favicon::fetch(&url, crate::site_icon::normalize) })
                    .await;
                let _ = this.update(cx, |view, cx| {
                    view.site_icons.left = view.site_icons.left.saturating_sub(1);
                    let first = view.vault.as_ref().and_then(|vault| {
                        vault
                            .entries()
                            .iter()
                            .find(|entry| entry.overview.kind == ItemKind::Login && icon_host(&entry.overview).as_deref() == Some(host.as_str()))
                            .map(|entry| entry.id)
                    });
                    match (icon, first) {
                        (Some(icon), Some(id)) => view.give_icon(id, &icon, false, cx),
                        _ => {
                            view.site_icons.failed.insert(host);
                        }
                    }
                    cx.notify();
                });
            }
            let _ = this.update(cx, |view, cx| {
                view.site_icons.running = false;
                view.site_icons.left = 0;
                if std::mem::take(&mut view.site_icons.again) {
                    view.fetch_missing_icons(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What the icon download is doing, for the settings page.
    pub(super) fn icon_status(&self) -> Option<String> {
        let state = &self.site_icons;
        if state.running {
            return Some(tr!("Getting icons… {count} {count|site|sites} left", count = state.left));
        }
        (self.settings.fetch_icons && !state.failed.is_empty())
            .then(|| tr!("{count} {count|site|sites} didn’t return an icon. Keycove will try again next time it starts.", count = state.failed.len()))
    }
}
