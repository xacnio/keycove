// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Offline password audit: weak, reused and old passwords, missing 2FA.
//! The opt-in breach check (HIBP range API) sends only the first five hex digits of each SHA-1.

use crate::model::{ItemKind, Overview};
use crate::strength::{Strength, estimate};
use crate::vault::UnlockedVault;
use crate::{ItemId, Result};
use keycove_i18n::t;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
pub const OLD_AFTER_DAYS: i64 = 365;

/// Sites known to offer TOTP 2FA, matched on the URL's host.
const TOTP_SITES: &[&str] = &[
    "google.com", "gmail.com", "youtube.com", "microsoft.com", "live.com", "outlook.com", "office.com",
    "apple.com", "icloud.com", "github.com", "gitlab.com", "bitbucket.org", "amazon.com", "amazon.com.tr",
    "aws.amazon.com", "facebook.com", "instagram.com", "twitter.com", "x.com", "linkedin.com",
    "discord.com", "reddit.com", "twitch.tv", "dropbox.com", "steampowered.com", "steamcommunity.com",
    "epicgames.com", "riotgames.com", "leagueoflegends.com", "battle.net", "ea.com", "ubisoft.com",
    "playstation.com", "xbox.com", "nintendo.com", "paypal.com", "binance.com", "binance.tr",
    "coinbase.com", "kraken.com", "btcturk.com", "paribu.com", "cloudflare.com", "digitalocean.com",
    "heroku.com", "vercel.com", "netlify.com", "npmjs.com", "docker.com", "atlassian.com", "slack.com",
    "notion.so", "figma.com", "zoom.us", "tiktok.com", "snapchat.com", "telegram.org", "proton.me",
    "protonmail.com", "tutanota.com", "yahoo.com", "yandex.com", "wordpress.com", "shopify.com",
    "stripe.com", "namecheap.com", "godaddy.com", "hetzner.com", "ovh.com", "linode.com", "vultr.com",
    "openai.com", "anthropic.com", "claude.ai", "kick.com", "patreon.com", "adobe.com", "evernote.com",
    "lastpass.com", "bitwarden.com", "1password.com", "trendyol.com", "hepsiburada.com", "n11.com",
    "sahibinden.com", "turkiye.gov.tr",
];

/// Overview extra key marking an item the audit ignores.
const IGNORED: &str = "audit_ignored";

/// Overview extra with first-found times: `{"breached": ms, "weak": ms, "reused": ms}`.
const FOUND: &str = "audit_found";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finding {
    Breached,
    Weak,
    Reused,
}

impl Finding {
    pub const ALL: [Finding; 3] = [Finding::Breached, Finding::Weak, Finding::Reused];

    fn key(self) -> &'static str {
        match self {
            Finding::Breached => "breached",
            Finding::Weak => "weak",
            Finding::Reused => "reused",
        }
    }

    fn present(self, issues: &Issues) -> bool {
        match self {
            Finding::Breached => issues.breached.is_some(),
            Finding::Weak => issues.weak.is_some(),
            Finding::Reused => issues.reused_with > 0,
        }
    }
}

pub fn found_at(overview: &Overview, finding: Finding) -> Option<i64> {
    overview.extra.get(FOUND)?.get(finding.key())?.as_i64()
}

/// Records first-found dates and drops dates of fixed problems. Writes quietly, only on change.
/// Without a breach check, breach dates are kept.
pub fn stamp_findings(vault: &mut UnlockedVault, report: &Report, breach_checked: bool, now_ms: i64) -> Result<()> {
    for (id, issues) in &report.items {
        let Some(entry) = vault.entry(*id) else {
            continue;
        };
        let mut dates = serde_json::Map::new();
        for finding in Finding::ALL {
            let known = found_at(&entry.overview, finding);
            let keep = if finding == Finding::Breached && !breach_checked {
                known
            } else if finding.present(issues) {
                Some(known.unwrap_or(now_ms))
            } else {
                None
            };
            if let Some(at) = keep {
                dates.insert(finding.key().to_owned(), at.into());
            }
        }
        let current = entry.overview.extra.get(FOUND).and_then(serde_json::Value::as_object);
        let unchanged = match current {
            Some(current) => *current == dates,
            None => dates.is_empty(),
        };
        if unchanged {
            continue;
        }
        vault.edit_overview_quietly(*id, |overview| {
            if dates.is_empty() {
                overview.extra.remove(FOUND);
            } else {
                overview.extra.insert(FOUND.to_owned(), serde_json::Value::Object(dates));
            }
        })?;
    }
    Ok(())
}

pub fn is_ignored(overview: &Overview) -> bool {
    overview.extra.get(IGNORED).and_then(serde_json::Value::as_bool).unwrap_or(false)
}

pub fn set_ignored(overview: &mut Overview, ignored: bool) {
    if ignored {
        overview.extra.insert(IGNORED.to_owned(), serde_json::Value::Bool(true));
    } else {
        overview.extra.remove(IGNORED);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Issues {
    pub weak: Option<Strength>,
    /// Other items sharing this password.
    pub reused_with: usize,
    /// Days since the last change, only past a year.
    pub old_days: Option<i64>,
    pub missing_2fa: bool,
    /// Breach count, once the breach check ran.
    pub breached: Option<u64>,
    /// Last password change, Unix ms.
    pub changed_at: i64,
}

impl Issues {
    /// Breached, weak or reused. Old and missing 2FA are only suggestions.
    pub fn at_risk(&self) -> bool {
        self.weak.is_some() || self.reused_with > 0 || self.breached.is_some()
    }

    pub fn any(&self) -> bool {
        self.weak.is_some()
            || self.reused_with > 0
            || self.old_days.is_some()
            || self.missing_2fa
            || self.breached.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Filter {
    All,
    Breached,
    Weak,
    Reused,
    Missing2fa,
    Old,
    /// Listed from [`crate::organize::renewals`], not from issues.
    Renewal,
}

impl Filter {
    pub const ALL: [Filter; 7] = [Filter::All, Filter::Breached, Filter::Weak, Filter::Reused, Filter::Missing2fa, Filter::Old, Filter::Renewal];

    pub fn key(self) -> &'static str {
        match self {
            Filter::All => "all",
            Filter::Breached => "breached",
            Filter::Weak => "weak",
            Filter::Reused => "reused",
            Filter::Missing2fa => "missing_2fa",
            Filter::Old => "old",
            Filter::Renewal => "renewal",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|filter| filter.key() == key.trim())
    }

    pub fn keeps(self, issues: &Issues) -> bool {
        match self {
            Filter::All => true,
            Filter::Breached => issues.breached.is_some(),
            Filter::Weak => issues.weak.is_some(),
            Filter::Reused => issues.reused_with > 0,
            Filter::Missing2fa => issues.missing_2fa,
            Filter::Old => issues.old_days.is_some(),
            Filter::Renewal => false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    /// Logins with a password, ignored ones excluded.
    pub checked: usize,
    /// Every checked login in vault order, with its issues.
    pub items: Vec<(ItemId, Issues)>,
    pub ignored: Vec<ItemId>,
    /// Neither breached, weak nor reused.
    pub strong: usize,
    pub weak: usize,
    pub reused: usize,
    pub old: usize,
    pub missing_2fa: usize,
    pub breached: usize,
    /// 0–100. Breached, weak and reused passwords weigh most.
    pub score: u8,
}

/// 90+ excellent, 75+ good, 50+ needs improvement, else at risk. Same on every app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Excellent,
    Good,
    NeedsImprovement,
    AtRisk,
}

impl Level {
    pub fn of(score: u8) -> Level {
        match score {
            90.. => Level::Excellent,
            75..90 => Level::Good,
            50..75 => Level::NeedsImprovement,
            _ => Level::AtRisk,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Level::Excellent => "excellent",
            Level::Good => "good",
            Level::NeedsImprovement => "needs_improvement",
            Level::AtRisk => "at_risk",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Level::Excellent => t("Excellent"),
            Level::Good => t("Good"),
            Level::NeedsImprovement => t("Needs improvement"),
            Level::AtRisk => t("At risk"),
        }
    }
}

impl Report {
    pub fn level(&self) -> Level {
        Level::of(self.score)
    }

    pub fn apply_breaches(&mut self, found: impl IntoIterator<Item = (ItemId, u64)>) {
        for (id, count) in found {
            // Items ignored since the audit are skipped.
            if let Some((_, issues)) = self.items.iter_mut().find(|(item, _)| *item == id) {
                issues.breached = Some(count);
            }
        }
        self.tally();
    }

    fn tally(&mut self) {
        self.weak = 0;
        self.reused = 0;
        self.old = 0;
        self.missing_2fa = 0;
        self.breached = 0;
        self.strong = 0;
        for (_, issues) in &self.items {
            self.strong += usize::from(!issues.at_risk());
            self.weak += usize::from(issues.weak.is_some());
            self.reused += usize::from(issues.reused_with > 0);
            self.old += usize::from(issues.old_days.is_some());
            self.missing_2fa += usize::from(issues.missing_2fa);
            self.breached += usize::from(issues.breached.is_some());
        }
        self.score = if self.checked == 0 {
            100
        } else {
            let penalty = self.items.iter().map(|(_, issues)| {
                let mut cost: f64 = 0.;
                if issues.weak.is_some() || issues.breached.is_some() {
                    cost += 1.;
                }
                if issues.reused_with > 0 {
                    cost += 1.;
                }
                if issues.old_days.is_some() {
                    cost += 0.25;
                }
                if issues.missing_2fa {
                    cost += 0.25;
                }
                cost.min(1.)
            });
            let penalty: f64 = penalty.sum();
            (100. * (1. - penalty / self.checked as f64)).round().clamp(0., 100.) as u8
        };
    }
}

/// Login ids and SHA-1 digests for the breach check. Wiped on drop.
pub struct BreachQuery {
    pub ids: Vec<ItemId>,
    pub digests: Zeroizing<Vec<[u8; 20]>>,
}

impl BreachQuery {
    /// Upper-case hex, as the range API lists them.
    pub fn hex(&self, index: usize) -> Zeroizing<String> {
        let mut out = Zeroizing::new(String::with_capacity(40));
        for byte in &self.digests[index] {
            out.push_str(&format!("{byte:02X}"));
        }
        out
    }

    /// Unique 5-digit prefixes: all the range API is asked about.
    pub fn prefixes(&self) -> Vec<String> {
        let mut prefixes: Vec<String> = (0..self.ids.len()).map(|index| self.hex(index)[..5].to_owned()).collect();
        prefixes.sort_unstable();
        prefixes.dedup();
        prefixes
    }

    /// Breached items with counts. `range(prefix)` returns the API answer for that prefix.
    pub fn found<'a>(&self, range: impl Fn(&str) -> Option<&'a str>) -> Vec<(ItemId, u64)> {
        let mut found = Vec::new();
        for (index, id) in self.ids.iter().enumerate() {
            let hex = self.hex(index);
            if let Some(answer) = range(&hex[..5]) {
                let count = range_count(answer, &hex[5..]);
                if count > 0 {
                    found.push((*id, count));
                }
            }
        }
        found
    }
}

/// Count for `suffix` (last 35 hex digits) in a `SUFFIX:COUNT` answer. 0 if absent or padding.
pub fn range_count(range: &str, suffix: &str) -> u64 {
    range
        .lines()
        .filter_map(|line| line.trim().split_once(':'))
        .find(|(candidate, _)| candidate.eq_ignore_ascii_case(suffix))
        .and_then(|(_, count)| count.trim().parse().ok())
        .unwrap_or(0)
}

/// Only the first five hex digits leave the device.
pub fn breach_digest(password: &str) -> Zeroizing<[u8; 20]> {
    Zeroizing::new(Sha1::digest(password.as_bytes()).into())
}

/// Password SHA-256 used to detect reuse. Wipe after use.
fn reuse_digest(password: &str) -> [u8; 32] {
    Sha256::digest(password.as_bytes()).into()
}

impl UnlockedVault {
    /// Logins using `password`, compared as the audit does. Counts archived and ignored, not trash.
    /// Logins in a locked section are skipped. 0 for an empty password.
    pub fn password_use_count(&self, password: &str) -> Result<usize> {
        if password.is_empty() {
            return Ok(0);
        }
        let wanted = Zeroizing::new(reuse_digest(password));
        let mut count = 0;
        for entry in self.entries() {
            if entry.locked || entry.overview.trashed || entry.overview.kind != ItemKind::Login {
                continue;
            }
            let details = self.details(entry.id)?;
            if let Some(stored) = details.password.as_ref().filter(|stored| !stored.is_empty()) {
                let digest = Zeroizing::new(reuse_digest(stored.expose()));
                count += usize::from(*digest == *wanted);
            }
        }
        Ok(count)
    }
}

pub fn breach_query(vault: &UnlockedVault) -> Result<BreachQuery> {
    let mut query = BreachQuery {
        ids: Vec::new(),
        digests: Zeroizing::new(Vec::with_capacity(vault.entries().len())),
    };
    for entry in vault.entries() {
        if entry.overview.trashed || entry.overview.kind != ItemKind::Login || is_ignored(&entry.overview) {
            continue;
        }
        let details = vault.details(entry.id)?;
        if let Some(password) = details.password.as_ref().filter(|password| !password.is_empty()) {
            query.ids.push(entry.id);
            query.digests.push(*breach_digest(password.expose()));
        }
    }
    Ok(query)
}

pub fn audit(vault: &UnlockedVault, now_ms: i64) -> Result<Report> {
    let mut report = Report::default();
    // Never grows and wipes itself: unsalted digests of the passwords.
    let mut digests: Vec<(Zeroizing<[u8; 32]>, usize)> = Vec::with_capacity(vault.entries().len());

    for entry in vault.entries() {
        let overview = &entry.overview;
        if !overview.active() || overview.kind != ItemKind::Login {
            continue;
        }
        let details = vault.details(entry.id)?;
        let Some(password) = details.password.as_ref().filter(|password| !password.is_empty()) else {
            continue;
        };
        if is_ignored(overview) {
            report.ignored.push(entry.id);
            continue;
        }
        let mut issues = Issues::default();
        let estimate = estimate(password.expose());
        if estimate.is_weak() {
            issues.weak = Some(estimate.strength);
        }
        let changed_at = details
            .password_history
            .iter()
            .map(|past| past.replaced_at)
            .max()
            .unwrap_or(overview.created_at);
        issues.changed_at = changed_at;
        let age_days = (now_ms - changed_at) / DAY_MS;
        if age_days > OLD_AFTER_DAYS {
            issues.old_days = Some(age_days);
        }
        issues.missing_2fa = !overview.has_totp && overview.urls.iter().any(|url| offers_totp(url));

        let digest = Zeroizing::new(reuse_digest(password.expose()));
        digests.push((digest, report.items.len()));
        report.items.push((entry.id, issues));
        report.checked += 1;
    }

    digests.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    for group in digests.chunk_by(|a, b| a.0 == b.0) {
        if group.len() > 1 {
            for (_, index) in group {
                report.items[*index].1.reused_with = group.len() - 1;
            }
        }
    }

    report.tally();
    Ok(report)
}

fn offers_totp(url: &str) -> bool {
    let host = crate::model::after_scheme(url)
        .split(['/', '?', '#', ':'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    TOTP_SITES
        .iter()
        .any(|site| host == *site || host.ends_with(&format!(".{site}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Details, Overview, PastPassword};
    use crate::vault::Vault;
    use crate::SecretString;

    #[test]
    fn score_levels() {
        let levels: Vec<&str> = [100, 90, 89, 75, 74, 50, 49, 0].map(|score| Level::of(score).key()).to_vec();
        assert_eq!(levels, ["excellent", "excellent", "good", "good", "needs_improvement", "needs_improvement", "at_risk", "at_risk"]);
        assert_eq!(Level::AtRisk.label(), "At risk");
    }
    use keycove_crypto::{KdfParams, SecretBytes};

    #[test]
    fn filters_keep_their_issue() {
        assert_eq!(Filter::ALL.map(Filter::key), ["all", "breached", "weak", "reused", "missing_2fa", "old", "renewal"]);
        assert_eq!(Filter::from_key(" missing_2fa"), Some(Filter::Missing2fa));
        assert_eq!(Filter::from_key("nope"), None);
        let healthy = Issues::default();
        assert!(Filter::All.keeps(&healthy));
        assert!(Filter::ALL[1..].iter().all(|filter| !filter.keeps(&healthy)));
        let reused = Issues { reused_with: 2, ..Issues::default() };
        assert!(Filter::Reused.keeps(&reused) && !Filter::Weak.keeps(&reused));
        let breached = Issues { breached: Some(7), weak: Some(Strength::Weak), ..Issues::default() };
        assert!(Filter::Breached.keeps(&breached) && Filter::Weak.keeps(&breached) && !Filter::Old.keeps(&breached));
        assert!(Filter::Old.keeps(&Issues { old_days: Some(400), ..Issues::default() }));
        assert!(Filter::Missing2fa.keeps(&Issues { missing_2fa: true, ..Issues::default() }));
        assert!(!Filter::Renewal.keeps(&breached));
    }

    fn login(title: &str, url: &str, password: &str) -> (Overview, Details) {
        let mut overview = Overview::new(ItemKind::Login, title);
        overview.urls = vec![url.to_owned()];
        let details = Details {
            password: Some(SecretString::new(password)),
            ..Default::default()
        };
        (overview, details)
    }

    #[test]
    fn finds_each_kind_of_issue() {
        let dir = tempfile::tempdir().unwrap();
        let (mut vault, _) =
            Vault::create_with(&dir.path().join("v"), &SecretBytes::from_slice(b"pw"), KdfParams::MINIMUM).unwrap();
        let weak = vault.add_many(vec![login("Weak", "https://example.org", "galatasaray")]).unwrap()[0];
        let shared = vault
            .add_many(vec![
                login("A", "https://a.example", "kX9#mQ2$vL7!pR4w"),
                login("B", "https://b.example", "kX9#mQ2$vL7!pR4w"),
            ])
            .unwrap();
        let github = vault.add_many(vec![login("GitHub", "https://github.com/login", "Tz8!qW3#nM6$rB1@")]).unwrap()[0];
        let (mut overview, mut details) = login("Old", "https://old.example", "Hy7$kP2!wQ9#zL4^");
        overview.created_at -= 400 * DAY_MS;
        details.password_history.push(PastPassword {
            password: SecretString::new("previous"),
            replaced_at: overview.created_at,
        });
        let old = vault.add(overview, &details).unwrap();
        let fine = vault.add_many(vec![login("Fine", "https://fine.example", "Mx4#vT8!qL2$wR6@")]).unwrap()[0];

        let report = audit(&vault, crate::now_ms()).unwrap();
        assert_eq!(report.checked, 6);
        let issues = |id| report.items.iter().find(|(item, _)| *item == id).map(|(_, issues)| issues.clone());
        assert!(issues(weak).unwrap().weak.is_some());
        assert_eq!(issues(shared[0]).unwrap().reused_with, 1);
        assert_eq!(issues(shared[1]).unwrap().reused_with, 1);
        assert!(issues(github).unwrap().missing_2fa);
        assert!(issues(old).unwrap().old_days.unwrap() >= 400);
        assert!(!issues(fine).unwrap().any());
        assert_eq!(report.strong, 3);
        assert_eq!((report.weak, report.reused, report.old, report.missing_2fa), (1, 2, 1, 1));
        assert!(report.score < 100 && report.score > 0);

        // The breach check: SHA-1 digests in, counts folded back into the report.
        let query = breach_query(&vault).unwrap();
        assert_eq!(query.ids.len(), 6);
        let at = query.ids.iter().position(|id| *id == weak).unwrap();
        let hex: String = query.digests[at].iter().map(|byte| format!("{byte:02X}")).collect();
        let expected: String = Sha1::digest(b"galatasaray").iter().map(|byte| format!("{byte:02X}")).collect();
        assert_eq!(hex, expected);
        let mut report = report;
        let before = report.score;
        report.apply_breaches([(weak, 120_000), (fine, 3)]);
        assert_eq!(report.breached, 2);
        assert_eq!(issues_of(&report, fine).breached, Some(3));
        assert_eq!(issues_of(&report, weak).breached, Some(120_000));
        assert!(report.score < before);
        assert_eq!(report.strong, 2);

        // Dates: noted once, kept while the problem stays, dropped when fixed.
        stamp_findings(&mut vault, &report, true, 1_000).unwrap();
        let overview = |vault: &UnlockedVault, id| vault.entry(id).unwrap().overview.clone();
        assert_eq!(found_at(&overview(&vault, weak), Finding::Weak), Some(1_000));
        assert_eq!(found_at(&overview(&vault, weak), Finding::Breached), Some(1_000));
        assert_eq!(found_at(&overview(&vault, github), Finding::Weak), None);
        let changed = overview(&vault, weak).updated_at;
        stamp_findings(&mut vault, &report, true, 2_000).unwrap();
        assert_eq!(found_at(&overview(&vault, weak), Finding::Weak), Some(1_000));
        assert_eq!(overview(&vault, weak).updated_at, changed);
        let fresh = audit(&vault, crate::now_ms()).unwrap();
        stamp_findings(&mut vault, &fresh, false, 3_000).unwrap();
        assert_eq!(found_at(&overview(&vault, weak), Finding::Breached), Some(1_000));
        stamp_findings(&mut vault, &fresh, true, 3_000).unwrap();
        assert_eq!(found_at(&overview(&vault, weak), Finding::Breached), None);
        assert_eq!(found_at(&overview(&vault, weak), Finding::Weak), Some(1_000));

        // An ignored login is left out of the counts.
        vault.edit_overview(shared[0], |overview| set_ignored(overview, true)).unwrap();
        let report = audit(&vault, crate::now_ms()).unwrap();
        assert_eq!(report.checked, 5);
        assert_eq!(report.ignored, [shared[0]]);
        assert_eq!(report.reused, 0);

        // How many logins use a password: ignored ones too, not the trash.
        assert_eq!(vault.password_use_count("kX9#mQ2$vL7!pR4w").unwrap(), 2);
        assert_eq!(vault.password_use_count("galatasaray").unwrap(), 1);
        assert_eq!(vault.password_use_count("kX9#mQ2$vL7!pR4").unwrap(), 0);
        assert_eq!(vault.password_use_count("").unwrap(), 0);
        vault.edit_overview(shared[1], |overview| overview.trashed = true).unwrap();
        assert_eq!(vault.password_use_count("kX9#mQ2$vL7!pR4w").unwrap(), 1);
        assert_eq!(*breach_digest("galatasaray"), <[u8; 20]>::from(Sha1::digest(b"galatasaray")));
    }

    fn issues_of(report: &Report, id: ItemId) -> Issues {
        report.items.iter().find(|(item, _)| *item == id).unwrap().1.clone()
    }

    #[test]
    fn matches_site_hosts() {
        assert!(offers_totp("https://accounts.google.com/x"));
        assert!(offers_totp("github.com"));
        assert!(!offers_totp("https://notgithub.com"));
    }
}
