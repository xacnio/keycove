//! Which logins belong to what the person is filling: a web page in a browser (its domain) or
//! an app (its package name).

use keycove_core::Overview;
use keycove_core::apps::Platform;
use keycove_core::model::registrable_domain;

/// Parts of package names that say nothing about whose app it is.
const NOISE: &[&str] = &[
    "com", "org", "net", "io", "app", "apps", "android", "mobile", "client", "main", "lite", "beta", "free", "pro",
    "prod", "release", "www", "co", "uk", "tr", "de",
];

/// How well a login fits, if at all. Higher is better.
pub(crate) fn score(overview: &Overview, web_domain: Option<&str>, package: Option<&str>) -> Option<u32> {
    if let Some(package) = package {
        let linked = overview
            .apps
            .iter()
            .any(|link| link.platform == Platform::Android && link.id.eq_ignore_ascii_case(package));
        if linked {
            return Some(300);
        }
    }
    if let Some(domain) = web_domain {
        let page = format!("https://{}", domain.trim().trim_end_matches('.'));
        return crate::url_fits(overview, &page).then_some(200);
    }
    let package = package?.to_lowercase();
    let words: Vec<&str> = package.split(['.', '_']).filter(|word| !NOISE.contains(word)).collect();
    // "instagram" of instagram.com in com.instagram.android.
    let by_site = overview.urls.iter().any(|url| {
        let domain = registrable_domain(url);
        let label = domain.split('.').next().unwrap_or_default();
        label.chars().count() >= 4 && words.contains(&label)
    });
    if by_site {
        return Some(150);
    }
    let title = overview.title.trim().to_lowercase().replace(' ', "");
    (title.chars().count() >= 4 && words.contains(&title.as_str())).then_some(100)
}
