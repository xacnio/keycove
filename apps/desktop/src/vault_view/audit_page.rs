//! Security audit page. The overview sorts every saved password into at risk (seen in
//! breaches), weak, reused and strong; each group opens as a list of its logins, with a way to
//! change the password on the site, ignore the login or move it to the trash. Items whose
//! renewal reminder is due, or soon, have a list of their own.

use keycove_i18n::{t, tr};
use super::{Category, VaultView, item_badge};
use crate::theme::{self, DANGER, DIM, MUTE, SUCCESS, TEXT, WARN, alpha, icon, icon_button, one_line, panel};
use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, div, linear_color_stop, linear_gradient};
use crate::theme::rgb;
use crate::theme::px;
use keycove_core::audit::{self, Finding, Issues, Report};
use keycove_core::ItemId;
use keycove_core::organize::{self, Renewal};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Group {
    AtRisk,
    Weak,
    Reused,
    Strong,
    Ignored,
}

impl Group {
    fn keeps(self, issues: &Issues) -> bool {
        match self {
            Group::AtRisk => issues.breached.is_some(),
            Group::Weak => issues.weak.is_some(),
            Group::Reused => issues.reused_with > 0,
            Group::Strong => !issues.at_risk(),
            Group::Ignored => false,
        }
    }

    /// The problem whose discovery date the list shows; `None` shows when the password changed.
    fn finding(self) -> Option<Finding> {
        match self {
            Group::AtRisk => Some(Finding::Breached),
            Group::Weak => Some(Finding::Weak),
            Group::Reused => Some(Finding::Reused),
            Group::Strong | Group::Ignored => None,
        }
    }

    fn look(self) -> (&'static str, u32) {
        match self {
            Group::AtRisk => ("UnlockX", DANGER),
            Group::Weak => ("Alert", DANGER),
            Group::Reused => ("CopyX", WARN),
            Group::Strong => ("ShieldCheck", SUCCESS),
            Group::Ignored => ("BellOff", MUTE),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Group::AtRisk => t("at risk"),
            Group::Weak => t("weak"),
            Group::Reused => t("reused"),
            Group::Strong => t("strong"),
            Group::Ignored => t("ignored"),
        }
    }

    fn explain(self, breach_checked: bool) -> &'static str {
        match self {
            Group::AtRisk => t("These passwords turned up in data breaches of other sites, so attackers try them first. Change them as soon as you can."),
            Group::Weak => t("These passwords are too simple and easy to guess."),
            Group::Reused => t("You use these passwords for more than one account. One breached account is enough to get into the others."),
            Group::Strong if breach_checked => t("Unique, strong, and not found in any known breach."),
            Group::Strong => t("Unique and strong. Check for breaches to be sure none of them leaked."),
            Group::Ignored => t("The audit leaves these logins alone. Turn the warnings back on from here."),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Sort {
    #[default]
    Name,
    /// Newest discovery first; for strong passwords, the oldest change first.
    Date,
}

#[derive(Default)]
pub(super) struct State {
    report: Option<Report>,
    /// The group whose list is open; the overview when `None`.
    open: Option<Group>,
    sort: Sort,
    about: bool,
    error: Option<SharedString>,
    /// Found by the last breach check; kept until the vault locks.
    breached: Option<Vec<(ItemId, u64)>>,
    checking: bool,
    /// Bumped when the vault locks, so a check still running drops its answer.
    run: u64,
    /// The items whose reminder is due or due within a week, soonest first.
    renewals: Vec<(ItemId, Renewal)>,
    /// Their list is open in place of the overview.
    renewals_open: bool,
}

impl VaultView {
    pub(super) fn run_audit(&mut self, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let now = keycove_core::now_ms();
        match audit::audit(vault, now) {
            Ok(mut report) => {
                let breach_checked = self.audit_page.breached.is_some();
                if let Some(breached) = &self.audit_page.breached {
                    report.apply_breaches(breached.iter().copied());
                }
                // A date that can't be written now is written by the next scan.
                let _ = audit::stamp_findings(vault, &report, breach_checked, now);
                self.audit_page.report = Some(report);
                self.audit_page.error = None;
            }
            Err(error) => self.audit_page.error = Some(tr!("Scan failed: {error}", error).into()),
        }
        self.load_renewals();
        cx.notify();
    }

    /// The reminders' list open (a renewal notification was clicked), or the overview.
    pub(super) fn audit_page_renewals_open(&mut self, open: bool) {
        self.audit_page.renewals_open = open;
    }

    /// The reminders due now or within a week, for their section.
    pub(super) fn load_renewals(&mut self) {
        let Some(vault) = self.vault.as_ref() else {
            return;
        };
        self.audit_page.renewals = organize::renewals(vault, keycove_core::now_ms())
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, renewal)| renewal.due() || renewal.soon())
            .collect();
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
        let run = self.audit_page.run;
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
                // The vault locked meanwhile: the answer belongs to nobody now.
                if this.audit_page.run != run {
                    return;
                }
                this.audit_page.checking = false;
                match counts {
                    Ok(counts) => {
                        let found: Vec<(ItemId, u64)> =
                            ids.into_iter().zip(counts).filter(|(_, count)| *count > 0).collect();
                        let none = found.is_empty();
                        this.audit_page.breached = Some(found);
                        this.run_audit(cx);
                        if none {
                            this.notify_toast(t("None of your passwords appeared in known breaches"), cx);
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

    /// Demo screens only: made-up breach answers for the first two logins, and `open` shown.
    pub(super) fn demo_audit(&mut self, open: Option<&str>, cx: &mut Context<Self>) {
        let ids: Vec<ItemId> = self.audit_page.report.iter().flat_map(|report| report.items.iter().map(|(id, _)| *id)).take(2).collect();
        self.audit_page.breached = Some(ids.into_iter().zip([52_331, 3]).collect());
        self.audit_page.open = match open {
            Some("risk") => Some(Group::AtRisk),
            Some("weak") => Some(Group::Weak),
            _ => None,
        };
        self.audit_page.about = open.is_none();
        self.run_audit(cx);
    }

    /// Forgets the report and the breach answers; a check still running drops its answer.
    pub(super) fn forget_audit(&mut self) {
        let run = self.audit_page.run + 1;
        self.audit_page = State { run, ..State::default() };
    }

    fn open_audit_item(&mut self, id: ItemId, cx: &mut Context<Self>) {
        self.set_category(Category::All, cx);
        self.select(Some(id), cx);
    }

    fn set_audit_ignored(&mut self, id: ItemId, ignored: bool, cx: &mut Context<Self>) {
        if let Some(vault) = self.vault.as_mut() {
            let _ = vault.edit_overview(id, |overview| audit::set_ignored(overview, ignored));
        }
        self.notify_toast(if ignored { t("The audit will leave this login alone") } else { t("Warnings are back on for this login") }, cx);
        self.run_audit(cx);
    }

    /// Copies a login's username or password, opened only for this.
    fn copy_from_audit(&mut self, id: ItemId, password: bool, cx: &mut Context<Self>) {
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        let text = if password {
            vault.details(id).ok().and_then(|details| details.password)
        } else {
            vault.entry(id).map(|entry| keycove_core::SecretString::new(&entry.overview.subtitle))
        };
        let Some(text) = text.filter(|text| !text.is_empty()) else {
            return;
        };
        let what = if password { t("Password") } else { t("Username") };
        // The password is cleared from the clipboard again; the username is no secret.
        self.copy_for(Some(id), text.expose(), what, password, cx);
    }

    fn trash_from_audit(&mut self, id: ItemId, cx: &mut Context<Self>) {
        if let Some(vault) = self.vault.as_mut() {
            let _ = vault.edit_overview(id, |overview| overview.trashed = true);
        }
        self.notify_toast(t("Moved to Trash"), cx);
        self.run_audit(cx);
    }

    pub(super) fn render_audit(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.audit_page;
        let mut body = div().max_w(px(960.)).flex().flex_col().gap(px(12.)).pb(px(16.));
        if page.renewals_open {
            body = body.child(self.renewal_list(cx));
        } else if let Some(report) = &page.report {
            body = match page.open {
                Some(group) => body.child(self.audit_list(report, group, cx)),
                None => body.child(self.audit_overview(report, cx)),
            };
        }
        if let Some(error) = &page.error {
            body = body.child(div().text_size(px(12.)).text_color(rgb(DANGER)).child(error.clone()));
        }
        div().id("audit-scroll").flex_1().min_w_0().overflow_y_scroll().child(body).into_any_element()
    }

    fn breach_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.audit_page;
        theme::secondary_button("breaches")
            .child(icon("Globe", DIM, 13.))
            .child(match (page.checking, page.breached.is_some()) {
                (true, _) => t("Checking…"),
                (false, true) => t("Check again"),
                (false, false) => t("Check for breaches"),
            })
            .when(page.checking, |button| button.opacity(0.5))
            .on_click(cx.listener(|this, _, _, cx| this.check_breaches(cx)))
            .into_any_element()
    }

    fn audit_overview(&self, report: &Report, cx: &mut Context<Self>) -> AnyElement {
        let page = &self.audit_page;
        let checked = page.breached.is_some();
        let header = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr!("{count} saved {count|password|passwords}", count = report.checked)),
            )
            .child(div().flex_1())
            .child(self.breach_button(cx))
            .child(
                theme::secondary_button("rescan")
                    .child(icon("Refresh", DIM, 13.))
                    .child(t("Scan again"))
                    .on_click(cx.listener(|this, _, _, cx| this.run_audit(cx))),
            );
        let mut cards = vec![];
        if checked {
            cards.push(self.group_card(Group::AtRisk, report.breached, checked, cx));
        }
        cards.push(self.group_card(Group::Weak, report.weak, checked, cx));
        cards.push(self.group_card(Group::Reused, report.reused, checked, cx));
        cards.push(self.group_card(Group::Strong, report.strong, checked, cx));
        if !checked {
            cards.push(self.unchecked_card(report.checked, cx));
        }
        cards.push(self.renewal_card(cx));
        if !report.ignored.is_empty() {
            cards.push(self.group_card(Group::Ignored, report.ignored.len(), checked, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(header)
            .child(
                div()
                    .text_size(px(11.5))
                    .line_height(px(17.))
                    .text_color(rgb(MUTE))
                    .child(if checked {
                        t("Breach check complete. Only the first 5 characters of each hash were sent to Have I Been Pwned.")
                    } else {
                        t("Breach checks are optional. Keycove sends only the first 5 characters of each password’s SHA-1 hash to Have I Been Pwned. It never sends the password or the full hash.")
                    }),
            )
            .children(cards)
            .child(self.about_panel(cx))
            .into_any_element()
    }

    fn group_card(&self, group: Group, count: usize, checked: bool, cx: &mut Context<Self>) -> AnyElement {
        let (glyph, color) = group.look();
        let shown = if count == 0 { MUTE } else { color };
        card_shell(SharedString::from(format!("group-{}", group as u8)), shown)
            .when(count > 0, |card| {
                card.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                    this.audit_page.open = Some(group);
                    cx.notify();
                }))
            })
            .child(card_text(glyph, shown, count.to_string(), group.label(), group.explain(checked)))
            .when(count > 0, |card| card.child(icon("ChevronRight", DIM, 16.)))
            .into_any_element()
    }

    /// How many reminders are due (or soon); opens their list.
    fn renewal_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let renewals = &self.audit_page.renewals;
        let count = renewals.len();
        let color = if renewals.iter().any(|(_, renewal)| renewal.due()) { DANGER } else if count > 0 { WARN } else { MUTE };
        card_shell("group-renewal".into(), color)
            .when(count > 0, |card| {
                card.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                    this.audit_page.renewals_open = true;
                    cx.notify();
                }))
            })
            .child(card_text(
                "Clock",
                color,
                count.to_string(),
                t("Due for renewal"),
                if count > 0 { t("Items whose reminder is due, or due within a week.") } else { t("No reminders due") },
            ))
            .when(count > 0, |card| card.child(icon("ChevronRight", DIM, 16.)))
            .into_any_element()
    }

    /// The items whose reminder is due or soon, each with the way to mark it renewed.
    fn renewal_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(vault) = self.vault.as_ref() else {
            return div().into_any_element();
        };
        let renewals = &self.audit_page.renewals;
        let color = if renewals.iter().any(|(_, renewal)| renewal.due()) { DANGER } else if renewals.is_empty() { MUTE } else { WARN };
        let back = div()
            .id("renewal-back")
            .flex()
            .items_center()
            .gap(px(4.))
            .cursor_pointer()
            .text_size(px(12.5))
            .text_color(rgb(DIM))
            .hover(|style| style.text_color(rgb(TEXT)))
            .child(icon("ChevronLeft", DIM, 14.))
            .child(t("Security audit"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.audit_page.renewals_open = false;
                cx.notify();
            }));
        let head = card_shell("renewal-head".into(), color).child(card_text(
            "Clock",
            color,
            renewals.len().to_string(),
            t("Due for renewal"),
            t("Items whose reminder is due, or due within a week."),
        ));
        let rows: Vec<AnyElement> = renewals
            .iter()
            .enumerate()
            .filter_map(|(index, (id, renewal))| {
                let id = *id;
                let overview = &vault.entry(id)?.overview;
                let (text, color) = super::organizing::renewal_words(renewal);
                Some(
                    theme::tabbable(
                        div()
                            .id(SharedString::from(format!("renewal-row-{index}")))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .px(px(14.))
                            .py(px(10.))
                            .border_b_1()
                            .border_color(alpha(theme::LINE, 0.6))
                            .cursor_pointer()
                            .hover(|style| style.bg(theme::hover())),
                    )
                    .child(item_badge(overview, 30.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(one_line(overview.title.clone()).text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD))
                            .when(!overview.subtitle.is_empty(), |text| {
                                text.child(one_line(overview.subtitle.clone()).text_size(px(11.5)).text_color(rgb(MUTE)))
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(12.))
                            .text_color(rgb(color))
                            .child(icon("Clock", color, 12.))
                            .child(text),
                    )
                    .child(
                        theme::secondary_button(SharedString::from(format!("renewed-{index}")))
                            .h(px(28.))
                            .child(icon("Check", DIM, 13.))
                            .child(t("Mark renewed"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.mark_renewed(id, cx);
                            })),
                    )
                    .child(icon("ChevronRight", MUTE, 14.))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_audit_item(id, cx)))
                    .into_any_element(),
                )
            })
            .collect();
        let empty = rows.is_empty();
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(back)
            .child(head)
            .child(
                panel().rounded(px(12.)).flex().flex_col().children(rows).when(empty, |list| {
                    list.child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(8.))
                            .py(px(28.))
                            .child(icon("ShieldCheck", SUCCESS, 26.))
                            .child(div().text_size(px(13.)).child(t("No reminders due"))),
                    )
                }),
            )
            .into_any_element()
    }

    fn unchecked_card(&self, count: usize, cx: &mut Context<Self>) -> AnyElement {
        let checking = self.audit_page.checking;
        card_shell("group-unchecked".into(), MUTE)
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.check_breaches(cx)))
            .child(card_text(
                "Globe",
                MUTE,
                count.to_string(),
                t("not checked"),
                t("Not looked up in breach databases yet. Keycove sends only the first 5 characters of each password’s hash."),
            ))
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(12.5))
                    .text_color(rgb(theme::accent_text()))
                    .child(if checking { t("Checking…") } else { t("Check now") }),
            )
            .into_any_element()
    }

    fn about_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let open = self.audit_page.about;
        let point = |title: &'static str, text: &'static str| {
            div()
                .flex()
                .gap(px(8.))
                .text_size(px(12.5))
                .line_height(px(19.))
                .child(div().pt(px(3.)).child(icon("Check", SUCCESS, 13.)))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(4.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(div().text_color(rgb(DIM)).child(text)),
                )
        };
        panel()
            .rounded(px(12.))
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .id("audit-about")
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .child(div().flex_1().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(t("What makes a password safe")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .text_size(px(12.))
                            .text_color(rgb(SUCCESS))
                            .child(if open { t("Collapse") } else { t("Expand") })
                            .child(icon(if open { "ChevronDown" } else { "ChevronRight" }, SUCCESS, 13.)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.audit_page.about = !open;
                        cx.notify();
                    })),
            )
            .when(open, |panel| {
                panel
                    .child(
                        div()
                            .text_size(px(12.5))
                            .line_height(px(19.))
                            .text_color(rgb(DIM))
                            .child(t("A safe password keeps your accounts and data out of other hands. The audit checks every saved password on this computer for three things:")),
                    )
                    .child(point(t("Strong:"), t("long and varied enough that it can’t be guessed or cracked.")))
                    .child(point(t("Unique:"), t("used for one account only, so one leak can’t open the others.")))
                    .child(point(t("Not leaked:"), t("absent from the databases of known breaches.")))
            })
            .into_any_element()
    }

    fn audit_list(&self, report: &Report, group: Group, cx: &mut Context<Self>) -> AnyElement {
        let Some(vault) = self.vault.as_ref() else {
            return div().into_any_element();
        };
        let page = &self.audit_page;
        let (glyph, color) = group.look();
        let mut rows: Vec<(ItemId, Issues)> = match group {
            Group::Ignored => report.ignored.iter().map(|id| (*id, Issues::default())).collect(),
            _ => report.items.iter().filter(|(_, issues)| group.keeps(issues)).cloned().collect(),
        };
        match page.sort {
            Sort::Name => rows.sort_by_cached_key(|(id, _)| {
                vault.entry(*id).map(|entry| entry.overview.title.to_lowercase()).unwrap_or_default()
            }),
            Sort::Date => match group.finding() {
                Some(finding) => rows.sort_by_key(|(id, _)| {
                    std::cmp::Reverse(vault.entry(*id).and_then(|entry| audit::found_at(&entry.overview, finding)).unwrap_or(0))
                }),
                None => rows.sort_by_key(|(_, issues)| issues.changed_at),
            },
        }
        let back = div()
            .id("audit-back")
            .flex()
            .items_center()
            .gap(px(4.))
            .cursor_pointer()
            .text_size(px(12.5))
            .text_color(rgb(DIM))
            .hover(|style| style.text_color(rgb(TEXT)))
            .child(icon("ChevronLeft", DIM, 14.))
            .child(t("Security audit"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.audit_page.open = None;
                cx.notify();
            }));
        let sort_chip = |id: &'static str, label: &'static str, sort: Sort| {
            let on = page.sort == sort;
            theme::tabbable(
                div()
                    .id(id)
                    .px(px(10.))
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .when(on, |chip| chip.bg(theme::field()).border_1().border_color(rgb(theme::LINE_STRONG)))
                    .when(!on, |chip| chip.text_color(rgb(DIM)).hover(|style| style.bg(theme::hover()))),
            )
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.audit_page.sort = sort;
                cx.notify();
            }))
        };
        let head = card_shell("audit-head".into(), color)
            .flex_col()
            .items_start()
            .child(card_text(glyph, color, rows.len().to_string(), group.label(), group.explain(page.breached.is_some())))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().text_size(px(12.)).text_color(rgb(MUTE)).child(t("Sort by")))
                    .child(sort_chip("sort-name", t("Name"), Sort::Name))
                    .child(sort_chip("sort-date", if group.finding().is_some() { t("Discovery date") } else { t("Oldest change") }, Sort::Date)),
            );
        let table_head = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(14.))
            .py(px(8.))
            .border_b_1()
            .border_color(rgb(theme::LINE))
            .text_size(px(11.))
            .text_color(rgb(MUTE))
            .child(div().w(px(230.)).child(t("Account")))
            .child(div().flex_1().child(t("Username")))
            .child(div().w(px(110.)).child(if group.finding().is_some() { t("Discovered") } else { t("Password changed") }))
            .child(div().w(px(230.)));
        let list: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .filter_map(|(index, (id, issues))| self.audit_row(index, *id, issues, group, cx))
            .collect();
        let empty = list.is_empty();
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(back)
            .child(head)
            .child(
                panel()
                    .rounded(px(12.))
                    .flex()
                    .flex_col()
                    .child(table_head)
                    .children(list)
                    .when(empty, |list| {
                        list.child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(8.))
                                .py(px(28.))
                                .child(icon("ShieldCheck", SUCCESS, 26.))
                                .child(div().text_size(px(13.)).child(t("No issues here"))),
                        )
                    }),
            )
            .into_any_element()
    }

    fn audit_row(&self, index: usize, id: ItemId, issues: &Issues, group: Group, cx: &mut Context<Self>) -> Option<AnyElement> {
        let vault = self.vault.as_ref()?;
        let entry = vault.entry(id)?;
        let overview = &entry.overview;
        // Opened only for the one login whose password is on show.
        let revealed = self
            .revealed
            .as_ref()
            .is_some_and(|(field, _)| field.as_ref() == format!("audit-pw-{id}"))
            .then(|| vault.details(id).ok().and_then(|details| details.password))
            .flatten();
        let mut marks = div().flex().items_center().gap(px(5.));
        for (on, glyph, color) in [
            (issues.breached.is_some(), "UnlockX", DANGER),
            (issues.weak.is_some(), "Alert", DANGER),
            (issues.reused_with > 0, "CopyX", WARN),
        ] {
            if on {
                marks = marks.child(icon(glyph, color, 12.));
            }
        }
        if let Some(count) = issues.breached {
            marks = marks.child(
                div()
                    .text_size(px(10.5))
                    .text_color(rgb(DANGER))
                    .child(tr!("Seen in breaches: {count}", count = thousands(count))),
            );
        } else if issues.reused_with > 0 {
            marks = marks.child(
                div()
                    .text_size(px(10.5))
                    .text_color(rgb(WARN))
                    .child(tr!("Used in {count} other {count|place|places}", count = issues.reused_with)),
            );
        }
        let ignored = group == Group::Ignored;
        let change_host = overview
            .urls
            .first()
            .map(|url| keycove_core::model::host_of(url))
            .filter(|host| !ignored && host.contains('.'));
        let actions = div()
            .w(px(230.))
            .flex()
            .items_center()
            .justify_end()
            .gap(px(4.))
            .children(change_host.map(|host| {
                div()
                    .id(SharedString::from(format!("change-{index}")))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .px(px(8.))
                    .h(px(28.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(rgb(SUCCESS))
                    .hover(|style| style.bg(alpha(SUCCESS, 0.1)))
                    .child(icon("ExternalLink", SUCCESS, 13.))
                    .child(t("Change on site"))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        // The well-known address sites send on to their own change-password page.
                        cx.open_url(&format!("https://{host}/.well-known/change-password"));
                    })
            }))
            .child(
                icon_button(SharedString::from(format!("ignore-{index}")), if ignored { "Refresh" } else { "BellOff" }, DIM)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.set_audit_ignored(id, !ignored, cx);
                    })),
            )
            .child(icon_button(SharedString::from(format!("trash-{index}")), "Trash", DIM).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.trash_from_audit(id, cx);
            })))
            .child(icon("ChevronRight", MUTE, 14.));
        Some(
            theme::tabbable(
                div()
                    .id(SharedString::from(format!("audit-row-{index}")))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(14.))
                    .py(px(10.))
                    .border_b_1()
                    .border_color(alpha(theme::LINE, 0.6))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme::hover())),
            )
            .child(
                div()
                    .w(px(230.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(item_badge(overview, 30.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(one_line(overview.title.clone()).text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD))
                            .child(marks),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .child(div().flex_1().min_w_0().child(one_line(overview.subtitle.clone()).text_size(px(14.)).text_color(rgb(TEXT))))
                            .when(!overview.subtitle.is_empty(), |line| {
                                line.child(small_button(format!("copy-user-{index}"), "Copy").on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.copy_from_audit(id, false, cx);
                                })))
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .child(match revealed.as_ref() {
                                Some(password) => div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(12.))
                                    .font_family(crate::theme::MONO)
                                    .child(super::spelled(password.expose()))
                                    .into_any_element(),
                                None => div().flex_1().text_color(rgb(DIM)).child(super::dots(10)).into_any_element(),
                            })
                            .child(small_button(format!("reveal-pw-{index}"), if revealed.is_some() { "EyeOff" } else { "Eye" }).on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    let key: SharedString = format!("audit-pw-{id}").into();
                                    let shown = this.revealed.as_ref().is_some_and(|(field, _)| *field == key);
                                    this.revealed = if shown { None } else { Some((key, std::time::Instant::now())) };
                                    cx.notify();
                                },
                            )))
                            .child(small_button(format!("copy-pw-{index}"), "Copy").on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.copy_from_audit(id, true, cx);
                            }))),
                    ),
            )
            .child(
                div()
                    .w(px(110.))
                    .text_size(px(12.))
                    .text_color(rgb(DIM))
                    .child(match group.finding() {
                        Some(finding) => audit::found_at(overview, finding).map(short_date).unwrap_or_default(),
                        None if issues.changed_at > 0 => short_date(issues.changed_at),
                        None => String::new(),
                    }),
            )
            .child(actions)
            .on_click(cx.listener(move |this, _, _, cx| this.open_audit_item(id, cx)))
            .into_any_element(),
        )
    }
}

/// A small icon button for a table row.
fn small_button(id: String, glyph: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(SharedString::from(id))
        .size(px(22.))
        .flex_shrink_0()
        .rounded(px(5.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|style| style.bg(theme::hover()))
        .child(icon(glyph, DIM, 12.))
}

/// A group's card: its colour fading in from the left over the panel.
fn card_shell(id: SharedString, color: u32) -> gpui::Stateful<gpui::Div> {
    panel()
        .id(id)
        .w_full()
        .rounded(px(12.))
        .px(px(18.))
        .py(px(16.))
        .flex()
        .items_center()
        .gap(px(14.))
        // Fainter on the light theme, where a strong tint turns muddy.
        .bg(linear_gradient(
            90.,
            linear_color_stop(alpha(color, if theme::is_light() { 0.16 } else { 0.28 }), 0.),
            linear_color_stop(alpha(color, 0.), 0.45),
        ))
}

fn card_text(glyph: &'static str, color: u32, count: String, label: &'static str, explain: &'static str) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(icon(glyph, color, 18.))
                .child(div().font_weight(FontWeight::BOLD).text_size(px(24.)).child(count))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(15.)).child(label)),
        )
        .child(div().text_size(px(12.5)).line_height(px(18.)).text_color(rgb(DIM)).child(explain))
}

/// A date as people here write it: `28.05.2024`, or `2024-05-28` in English.
fn short_date(ms: i64) -> String {
    let iso = keycove_core::export::date_text(ms, 0);
    match keycove_i18n::current() {
        keycove_i18n::Lang::Tr => {
            let mut parts = iso.split('-');
            let (year, month, day) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
            format!("{day}.{month}.{year}")
        }
        keycove_i18n::Lang::En => iso,
    }
}

/// `1234567` → `1.234.567`.
pub(crate) fn thousands(value: u64) -> String {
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
