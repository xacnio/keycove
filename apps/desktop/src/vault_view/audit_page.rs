//! Security audit page: a score, what is wrong, and a shortcut to fix each item.

use keycove_i18n::{t, tr};
use super::{Category, VaultView};
use crate::theme::{self, accent_text, DANGER, DIM, MONO, MUTE, SUCCESS, WARN, alpha, icon, monogram, one_line, panel};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, rgb};
use crate::theme::px;
use keycove_core::audit::{self, Issues, Report};
use keycove_core::strength::Strength;
use keycove_core::ItemId;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Filter {
    #[default]
    All,
    Weak,
    Reused,
    Missing2fa,
    Old,
    Breached,
}

impl Filter {
    fn keeps(self, issues: &Issues) -> bool {
        match self {
            Filter::All => true,
            Filter::Weak => issues.weak.is_some(),
            Filter::Reused => issues.reused_with > 0,
            Filter::Missing2fa => issues.missing_2fa,
            Filter::Old => issues.old_days.is_some(),
            Filter::Breached => issues.breached.is_some(),
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    report: Option<Report>,
    filter: Filter,
    error: Option<SharedString>,
    /// Found by the last breach check, kept so a rescan does not lose them.
    breached: Option<Vec<(ItemId, u64)>>,
    checking: bool,
}

impl VaultView {
    pub(super) fn run_audit(&mut self, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_ref() else {
            return;
        };
        match audit::audit(vault, keycove_core::now_ms()) {
            Ok(mut report) => {
                if let Some(breached) = &self.audit_page.breached {
                    report.apply_breaches(breached.iter().copied());
                }
                self.audit_page.report = Some(report);
                self.audit_page.error = None;
            }
            Err(error) => self.audit_page.error = Some(tr!("Scan failed: {error}", error).into()),
        }
        cx.notify();
    }

    /// Asks Have I Been Pwned about every login password, sending only the first five hex
    /// digits of each SHA-1. Runs only when the user presses the button.
    fn check_breaches(&mut self, cx: &mut Context<Self>) {
        if self.audit_page.checking {
            return;
        }
        let Some(vault) = self.vault.as_ref() else {
            return;
        };
        let query = match audit::breach_query(vault) {
            Ok(query) => query,
            Err(error) => {
                self.audit_page.error = Some(tr!("Couldn’t start breach check: {error}", error).into());
                cx.notify();
                return;
            }
        };
        self.audit_page.checking = true;
        self.audit_page.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let audit::BreachQuery { ids, digests } = query;
            let counts = cx
                .background_executor()
                .spawn(async move { keycove_drive::pwned::counts(&digests) })
                .await;
            let _ = this.update(cx, |this, cx| {
                // Left the page meanwhile: its results were forgotten on purpose.
                if this.category != Category::Audit {
                    return;
                }
                this.audit_page.checking = false;
                match counts {
                    Ok(counts) => {
                        let found: Vec<(ItemId, u64)> = ids
                            .into_iter()
                            .zip(counts)
                            .filter(|(_, count)| *count > 0)
                            .collect();
                        let none = found.is_empty();
                        this.audit_page.breached = Some(found);
                        this.run_audit(cx);
                        if none {
                            this.notify_toast(t("None of your passwords appeared in known breaches"), cx);
                        } else {
                            this.audit_page.filter = Filter::Breached;
                        }
                    }
                    Err(error) => {
                        this.audit_page.error = Some(tr!("Couldn’t check for breaches: {error}", error).into())
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn forget_audit(&mut self) {
        self.audit_page = State::default();
    }

    fn fix_item(&mut self, id: ItemId, window: &mut Window, cx: &mut Context<Self>) {
        self.set_category(Category::All, cx);
        self.select(Some(id), cx);
        self.open_editor(Some(id), window, cx);
    }

    pub(super) fn render_audit(&self, cx: &mut Context<Self>) -> AnyElement {
        let header = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(t("Security audit")))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTE))
                    .child(t("· Scans run on this computer")),
            )
            .child(div().flex_1())
            .child(
                theme::secondary_button("breaches")
                    .child(icon("Globe", DIM, 13.))
                    .child(if self.audit_page.checking { t("Checking…") } else { t("Check for breaches") })
                    .when(self.audit_page.checking, |button| button.opacity(0.5))
                    .on_click(cx.listener(|this, _, _, cx| this.check_breaches(cx))),
            )
            .child(
                theme::secondary_button("rescan")
                    .child(icon("Refresh", DIM, 13.))
                    .child(t("Scan again"))
                    .on_click(cx.listener(|this, _, _, cx| this.run_audit(cx))),
            );
        let note = div()
            .text_size(px(11.5))
            .line_height(px(17.))
            .text_color(rgb(MUTE))
            .child(match &self.audit_page.breached {
                None => t("Breach checks are optional. Keycove sends only the first 5 characters of each password’s SHA-1 hash to Have I Been Pwned. It never sends the password or the full hash."),
                Some(_) => t("Breach check complete. Only the first 5 characters of each hash were sent to Have I Been Pwned."),
            });
        let mut page = div().max_w(px(960.)).flex().flex_col().gap(px(12.)).pb(px(12.)).child(header).child(note);
        if let Some(error) = &self.audit_page.error {
            page = page.child(div().text_size(px(12.)).text_color(rgb(DANGER)).child(error.clone()));
        }
        if let Some(report) = &self.audit_page.report {
            page = page
                .child(score_card(report))
                .child(self.filters(report, cx))
                .child(self.issue_list(report, cx));
        }
        div()
            .id("audit-scroll")
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .child(page)
            .into_any_element()
    }

    fn filters(&self, report: &Report, cx: &mut Context<Self>) -> AnyElement {
        let tile = |id: &'static str, filter: Filter, glyph: &'static str, color: u32, count: usize, label: &'static str, hint: &'static str| {
            let on = self.audit_page.filter == filter;
            theme::tabbable(
                panel()
                    .id(id)
                    .flex_1()
                    .rounded(px(10.))
                    .p(px(12.))
                    .cursor_pointer()
                    .when(on, |tile| tile.border_color(alpha(color, 0.7)).bg(theme::field()))
                    .when(!on, |tile| tile.hover(|style| style.border_color(rgb(theme::LINE_STRONG)))),
            )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .child(icon(glyph, if count == 0 { MUTE } else { color }, 14.))
                        .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).child(label)),
                )
                .child(
                    div()
                        .mt(px(8.))
                        .font_family(MONO)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(22.))
                        .text_color(if count == 0 { rgb(MUTE) } else { rgb(theme::TEXT) })
                        .child(count.to_string()),
                )
                .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(hint))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.audit_page.filter = if this.audit_page.filter == filter { Filter::All } else { filter };
                    cx.notify();
                }))
        };
        div()
            .flex()
            .gap(px(8.))
            .when(self.audit_page.breached.is_some(), |row| {
                row.child(tile("f-breached", Filter::Breached, "Globe", DANGER, report.breached, t("Compromised"), t("Found in known breaches")))
            })
            .child(tile("f-weak", Filter::Weak, "Shield", DANGER, report.weak, t("Weak"), t("Easy to guess")))
            .child(tile("f-reused", Filter::Reused, "Copy", WARN, report.reused, t("Reused"), t("One breach puts all these accounts at risk")))
            .child(tile("f-2fa", Filter::Missing2fa, "Clock", theme::LINK, report.missing_2fa, t("2FA available"), t("This site supports an Authenticator")))
            .child(tile("f-old", Filter::Old, "History", DIM, report.old, t("Old"), t("Unchanged for over a year")))
            .into_any_element()
    }

    fn issue_list(&self, report: &Report, cx: &mut Context<Self>) -> AnyElement {
        let Some(vault) = self.vault.as_ref() else {
            return div().into_any_element();
        };
        let filter = self.audit_page.filter;
        let rows: Vec<AnyElement> = report
            .items
            .iter()
            .filter(|(_, issues)| filter.keeps(issues))
            .filter_map(|(id, issues)| {
                let entry = vault.entry(*id)?;
                let id = *id;
                let mut chips = div().flex().gap(px(5.));
                if let Some(count) = issues.breached {
                    chips = chips.child(issue_chip(tr!("Seen in breaches: {count}", count = thousands(count)), DANGER));
                }
                if let Some(strength) = issues.weak {
                    chips = chips.child(issue_chip(
                        if strength == Strength::VeryWeak { t("Very weak") } else { t("Weak") },
                        DANGER,
                    ));
                }
                if issues.reused_with > 0 {
                    chips = chips.child(issue_chip(tr!("Used in {count} other {count|place|places}", count = issues.reused_with), WARN));
                }
                if issues.missing_2fa {
                    chips = chips.child(issue_chip(t("No 2FA"), theme::LINK));
                }
                if let Some(days) = issues.old_days {
                    chips = chips.child(issue_chip(tr!("{years} {years|year|years}", years = (days / 365).max(1)), DIM));
                }
                Some(
                    theme::tabbable(
                        div()
                            .id(SharedString::from(format!("audit-{id:?}")))
                            .flex()
                            .items_center()
                            .gap(px(11.))
                            .px(px(10.))
                            .py(px(8.))
                            .rounded(px(7.))
                            .cursor_pointer()
                            .hover(|style| style.bg(theme::hover())),
                    )
                        .child(monogram(&entry.overview.title, 30.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(one_line(entry.overview.title.clone()).text_size(px(12.5)).font_weight(FontWeight::MEDIUM))
                                .child(one_line(entry.overview.subtitle.clone()).text_size(px(11.)).text_color(rgb(MUTE))),
                        )
                        .child(chips)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .pl(px(8.))
                                .text_size(px(12.))
                                .text_color(rgb(accent_text()))
                                .child(t("Fix"))
                                .child(icon("ChevronRight", accent_text(), 13.)),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| this.fix_item(id, window, cx)))
                        .into_any_element(),
                )
            })
            .collect();
        let empty = rows.is_empty();
        panel()
            .rounded(px(10.))
            .p(px(4.))
            .flex()
            .flex_col()
            .children(rows)
            .when(empty, |list| {
                list.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(8.))
                        .py(px(28.))
                        .child(icon("ShieldCheck", SUCCESS, 26.))
                        .child(div().text_size(px(13.)).child(t("No issues here")))
                        .child(div().text_size(px(11.)).text_color(rgb(MUTE)).child(t("No passwords need attention in this category."))),
                )
            })
            .into_any_element()
    }
}

/// `1234567` → `1.234.567`.
pub(super) fn thousands(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(match keycove_i18n::current() {
                keycove_i18n::Lang::Tr => '.',
                keycove_i18n::Lang::En => ',',
            });
        }
        out.push(digit);
    }
    out
}

fn issue_chip(text: impl Into<SharedString>, color: u32) -> AnyElement {
    div()
        .px(px(7.))
        .h(px(20.))
        .flex()
        .items_center()
        .rounded(px(5.))
        .bg(alpha(color, 0.1))
        .border_1()
        .border_color(alpha(color, 0.3))
        .text_size(px(11.))
        .text_color(rgb(color))
        .child(text.into())
        .into_any_element()
}

fn score_card(report: &Report) -> AnyElement {
    let score = report.score;
    let (label, color) = match score {
        90.. => (t("Excellent"), SUCCESS),
        75..90 => (t("Good"), SUCCESS),
        50..75 => (t("Needs improvement"), WARN),
        _ => (t("At risk"), DANGER),
    };
    let troubled = report.items.len();
    panel()
        .rounded(px(10.))
        .p(px(18.))
        .flex()
        .items_center()
        .gap(px(22.))
        .child(
            div()
                .size(px(88.))
                .flex_shrink_0()
                .rounded_full()
                .border(px(5.))
                .border_color(rgb(color))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .font_family(MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(28.))
                        .child(score.to_string()),
                )
                .child(div().text_size(px(10.)).text_color(rgb(MUTE)).child("/ 100")),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(color)).child(label))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(rgb(DIM))
                        .child(tr!("{checked} {checked|login|logins} scanned · {troubled} {troubled|needs|need} attention", checked = report.checked, troubled)),
                )
                .child(
                    div()
                        .mt(px(4.))
                        .h(px(4.))
                        .w_full()
                        .rounded_full()
                        .bg(rgb(theme::LINE))
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(f32::from(score) / 100.))
                                .rounded_full()
                                .bg(rgb(color)),
                        ),
                ),
        )
        .into_any_element()
}
