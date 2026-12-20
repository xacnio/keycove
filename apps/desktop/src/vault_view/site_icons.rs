//! Site icons for logins that have none: shared from another login on the same host, or, when
//! the person allows it, asked of the site itself (see `keycove_drive::favicon`). Which logins
//! take an icon is `keycove_core::site_icons`, shared with the phones.

use keycove_i18n::tr;
use super::VaultView;
use gpui::Context;
use keycove_core::ItemId;
use keycove_core::site_icons;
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

impl VaultView {
    /// Gives a login an icon that is already checked (from [`crate::site_icon`]), and with it
    /// every other login on the same host that has none. `replace` swaps the login's own icon
    /// too: the site may have a new one.
    pub(super) fn give_icon(&mut self, id: ItemId, icon: &str, replace: bool, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_mut() else { return };
        site_icons::give(vault, id, icon, replace);
        cx.notify();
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
        let failed = &self.site_icons.failed;
        let sites = site_icons::sites_to_ask(vault.entries(), |host| failed.contains(host));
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
                    .spawn(async move { keycove_drive::site_icon::fetch(&url) })
                    .await;
                let _ = this.update(cx, |view, cx| {
                    view.site_icons.left = view.site_icons.left.saturating_sub(1);
                    let first = view.vault.as_ref().and_then(|vault| site_icons::first_on_host(vault.entries(), &host));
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
