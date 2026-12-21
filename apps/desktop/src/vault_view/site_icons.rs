// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Fills in missing login icons: from another login on the same host or, if allowed, fetched
//! from the site (`keycove_drive::favicon`). Selection rules: `keycove_core::site_icons`.

use keycove_i18n::tr;
use super::VaultView;
use gpui::Context;
use keycove_core::ItemId;
use keycove_core::site_icons;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct State {
    running: bool,
    /// Run again when the round ends: logins arrived meanwhile.
    again: bool,
    /// Hosts with no usable icon; not retried until restart.
    failed: HashSet<String>,
    left: usize,
}

impl VaultView {
    /// Applies a checked icon to the login and every icon-less login on the same host. `replace`
    /// also swaps the login's own icon (the site may have a new one).
    pub(super) fn give_icon(&mut self, id: ItemId, icon: &str, replace: bool, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_mut() else { return };
        site_icons::give(vault, id, icon, replace);
        cx.notify();
    }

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

    pub(super) fn icon_status(&self) -> Option<String> {
        let state = &self.site_icons;
        if state.running {
            return Some(tr!("Getting icons… {count} {count|site|sites} left", count = state.left));
        }
        (self.settings.fetch_icons && !state.failed.is_empty())
            .then(|| tr!("{count} {count|site|sites} didn’t return an icon. Keycove will try again next time it starts.", count = state.failed.len()))
    }
}
