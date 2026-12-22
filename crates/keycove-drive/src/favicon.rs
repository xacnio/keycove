// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Site icons fetched from the site itself (no icon service learns the vault's sites). https with
//! a domain name only, never IPs or local names. Blocking; call off the UI thread.

use base64::Engine;
use std::time::Duration;

/// Icons are named in the head.
const MAX_PAGE: u64 = 512 * 1024;
const MAX_ICON: u64 = 256 * 1024;
/// Page-named icons tried before `/favicon.ico`.
const MAX_TRIES: usize = 3;

/// `accept` decodes and shrinks each image found; the first it takes is returned.
pub fn fetch<T>(url: &str, mut accept: impl FnMut(&[u8]) -> Option<T>) -> Option<T> {
    let authority = https_authority(url)?;
    let agent = agent();
    let home = format!("https://{authority}/");
    let mut tried = Vec::new();
    let mut base = home.clone();
    if let Some((final_url, page)) = get(&agent, &home, MAX_PAGE, true) {
        base = final_url;
        let text = String::from_utf8_lossy(&page);
        for candidate in icon_links(&text, &base).into_iter().take(MAX_TRIES) {
            let bytes = match candidate.strip_prefix("data:") {
                Some(data) => decode_data(data),
                None if https_authority(&candidate).is_none() => None,
                None => get(&agent, &candidate, MAX_ICON, false).map(|(_, bytes)| bytes),
            };
            if let Some(found) = bytes.and_then(|bytes| accept(&bytes)) {
                return Some(found);
            }
            tried.push(candidate);
        }
    }
    // The page's own host first: `example.com` often moves to `www.example.com`.
    let mut fallbacks = vec![format!("https://{}/favicon.ico", https_authority(&base).unwrap_or(authority.clone()))];
    fallbacks.push(format!("https://{authority}/favicon.ico"));
    fallbacks.dedup();
    fallbacks
        .into_iter()
        .filter(|url| !tried.contains(url))
        .find_map(|url| get(&agent, &url, MAX_ICON, false).and_then(|(_, bytes)| accept(&bytes)))
}

/// Only the bundle id is sent.
const APP_STORE_LOOKUP: &str = "https://itunes.apple.com/lookup?bundleId=";
const MAX_LOOKUP: u64 = 128 * 1024;

/// iOS app icon via the App Store lookup. Only the bundle id is sent. None on any failure.
pub fn app_store<T>(bundle_id: &str, accept: impl FnOnce(&[u8]) -> Option<T>) -> Option<T> {
    let bundle_id = bundle_id.trim();
    let valid = !bundle_id.is_empty()
        && bundle_id.len() <= 255
        && bundle_id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if !valid {
        return None;
    }
    let agent = agent();
    let (_, answer) = get(&agent, &format!("{APP_STORE_LOOKUP}{bundle_id}"), MAX_LOOKUP, false)?;
    let artwork = app_store_artwork(&answer)?;
    let (_, bytes) = get(&agent, &artwork, MAX_ICON, false)?;
    accept(&bytes)
}

/// First result's `artworkUrl100`, else `artworkUrl60`, else `artworkUrl512`; https only.
pub fn app_store_artwork(answer: &[u8]) -> Option<String> {
    let answer: serde_json::Value = serde_json::from_slice(answer).ok()?;
    let first = answer.get("results")?.as_array()?.first()?;
    ["artworkUrl100", "artworkUrl60", "artworkUrl512"]
        .into_iter()
        .filter_map(|key| first.get(key)?.as_str())
        .map(str::trim)
        .find(|url| url.starts_with("https://") && https_authority(url).is_some())
        .map(str::to_owned)
}

fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::WebPki)
        .unversioned_rustls_crypto_provider(crate::crypto())
        .build();
    let config = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .max_redirects(4)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(6)))
        .timeout_global(Some(Duration::from_secs(12)))
        // Some sites refuse requests without a browser-like agent.
        .user_agent("Mozilla/5.0 (compatible; Keycove site icon)")
        .build();
    ureq::Agent::with_parts(config, ureq::unversioned::transport::DefaultConnector::default(), PublicOnly::default())
}

/// Every connection asks here first, so an icon link or a redirect can't reach a device on this
/// network either.
#[derive(Debug, Default)]
struct PublicOnly(ureq::unversioned::resolver::DefaultResolver);

impl ureq::unversioned::resolver::Resolver for PublicOnly {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: ureq::unversioned::transport::NextTimeout,
    ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        let found = self.0.resolve(uri, config, timeout)?;
        // The system's proxy is often on this network, and looks the site up itself.
        if config.proxy().is_some() {
            return Ok(found);
        }
        if https_authority(&uri.to_string()).is_none() || !found.iter().all(|address| public(address.ip())) {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(found)
    }
}

fn public(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    match ip {
        IpAddr::V4(ip) => {
            let [first, second, ..] = ip.octets();
            !(ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || ip.is_multicast()
                || first == 0
                // Shared by a provider's customers (RFC 6598); also Tailscale.
                || (first == 100 && (64..128).contains(&second)))
        }
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(ip) => public(IpAddr::V4(ip)),
            None => {
                let first = ip.segments()[0];
                !(ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() || first & 0xfe00 == 0xfc00 || first & 0xffc0 == 0xfe80)
            }
        },
    }
}

/// Final address and body, at most `limit` bytes; HTML only when `page`.
fn get(agent: &ureq::Agent, url: &str, limit: u64, page: bool) -> Option<(String, Vec<u8>)> {
    use ureq::ResponseExt;
    let mut response = agent.get(url).call().ok()?;
    if !response.status().is_success() {
        return None;
    }
    let kind = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if page && !kind.is_empty() && !kind.contains("html") {
        return None;
    }
    if !page && (kind.contains("html") || kind.contains("svg")) {
        return None;
    }
    let final_url = response.get_uri().to_string();
    let body = if page {
        let mut reader = response.body_mut().with_config().limit(u64::MAX).reader();
        let mut out = Vec::new();
        std::io::Read::read_to_end(&mut std::io::Read::take(&mut reader, limit), &mut out).ok()?;
        out
    } else {
        response.body_mut().with_config().limit(limit).read_to_vec().ok()?
    };
    Some((final_url, body))
}

fn https_authority(url: &str) -> Option<String> {
    let rest = url.trim().strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit('@').next()?.to_ascii_lowercase();
    let host = authority.split(':').next()?;
    let named = host.contains('.')
        && !host.ends_with(".local")
        && !host.ends_with(".localhost")
        && host.parse::<std::net::IpAddr>().is_err()
        && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
    named.then_some(authority)
}

/// Best first: sizes near 64 px; SVG is skipped.
fn icon_links(html: &str, base: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let head_end = lower.find("</head").unwrap_or(lower.len());
    let mut found: Vec<(u32, String)> = Vec::new();
    let mut at = 0;
    while at < head_end
        && let Some(start) = lower[at..head_end].find("<link")
    {
        let start = at + start + "<link".len();
        let end = lower[start..].find('>').map_or(lower.len(), |end| start + end);
        at = end;
        let attributes = attributes(&html[start..end]);
        let get = |name: &str| attributes.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str());
        let rel = get("rel").unwrap_or_default().to_ascii_lowercase();
        let tokens: Vec<&str> = rel.split_ascii_whitespace().collect();
        let touch = tokens.iter().any(|token| token.starts_with("apple-touch-icon"));
        if !touch && !tokens.contains(&"icon") {
            continue;
        }
        let Some(href) = get("href").filter(|href| !href.trim().is_empty()) else { continue };
        let svg = get("type").is_some_and(|kind| kind.contains("svg"))
            || href.split(['?', '#']).next().is_some_and(|path| path.to_ascii_lowercase().ends_with(".svg"))
            || href.trim_start().to_ascii_lowercase().starts_with("data:image/svg");
        if svg {
            continue;
        }
        let size = get("sizes")
            .and_then(|sizes| sizes.split(['x', 'X']).next())
            .and_then(|width| width.trim().parse::<u32>().ok())
            .unwrap_or(if touch { 180 } else { 24 });
        // Nearest to 64 px wins; below 32 only when nothing else is offered.
        let score = if size < 32 { 1000 + (32 - size) } else { size.abs_diff(64) };
        if let Some(url) = resolve(base, href) {
            found.push((score, url));
        }
    }
    found.sort_by_key(|(score, _)| *score);
    let mut urls: Vec<String> = found.into_iter().map(|(_, url)| url).collect();
    urls.dedup();
    urls
}

fn attributes(tag: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = tag;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() {
            return out;
        }
        let name_end = rest.find(|c: char| c.is_whitespace() || c == '=' || c == '/').unwrap_or(rest.len());
        let name = rest[..name_end].to_ascii_lowercase();
        rest = rest[name_end..].trim_start();
        let mut value = String::new();
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            match after.chars().next() {
                Some(quote @ ('"' | '\'')) => {
                    let inner = &after[1..];
                    let end = inner.find(quote).unwrap_or(inner.len());
                    value = inner[..end].to_owned();
                    rest = inner.get(end + 1..).unwrap_or_default();
                }
                _ => {
                    let end = after.find(char::is_whitespace).unwrap_or(after.len());
                    value = after[..end].to_owned();
                    rest = &after[end..];
                }
            }
        }
        if !name.is_empty() {
            out.push((name, value.replace("&amp;", "&")));
        }
    }
}

/// Absolute `https` or `data:` address for `href` on the page at `base`.
fn resolve(base: &str, href: &str) -> Option<String> {
    let href = href.trim();
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("data:") || lower.starts_with("https://") {
        return Some(href.to_owned());
    }
    let other_scheme = href.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    });
    if other_scheme {
        return None;
    }
    let rest = base.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if let Some(elsewhere) = href.strip_prefix("//") {
        return Some(format!("https://{elsewhere}"));
    }
    if href.starts_with('/') {
        return Some(format!("https://{authority}{href}"));
    }
    let path = rest[authority.len()..].split(['?', '#']).next().unwrap_or_default();
    let folder = path.rfind('/').map_or("/", |slash| &path[..=slash]);
    Some(format!("https://{authority}{folder}{href}"))
}

fn decode_data(data: &str) -> Option<Vec<u8>> {
    let (meta, payload) = data.split_once(',')?;
    if !meta.to_ascii_lowercase().ends_with(";base64") || payload.len() > (MAX_ICON as usize) * 4 / 3 {
        return None;
    }
    base64::engine::general_purpose::STANDARD.decode(payload.trim()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses() {
        for ip in ["127.0.0.1", "10.0.0.1", "192.168.1.1", "172.16.0.1", "169.254.169.254", "100.64.0.1", "0.0.0.0", "::1", "fe80::1", "fd00::1", "::ffff:10.0.0.1"] {
            assert!(!public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "100.128.0.1", "2606:4700::1111", "::ffff:1.1.1.1"] {
            assert!(public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn finds_the_named_icons_best_first() {
        let html = r#"<html><head>
            <link rel="stylesheet" href="/a.css">
            <LINK REL="shortcut icon" href="/favicon.ico">
            <link rel=icon type="image/svg+xml" href="/icon.svg">
            <link rel="icon" sizes="32x32" href="img/i32.png?v=1&amp;x=2">
            <link rel="apple-touch-icon" href="https://cdn.example.net/touch.png" />
            <link rel="icon" sizes="16x16" href="//static.example.com/i16.png">
            <link rel="icon" href="javascript:alert(1)">
            </head><body><link rel="icon" href="/late.png"></body>"#;
        let links = icon_links(html, "https://www.example.com/app/index.html");
        assert_eq!(
            links,
            vec![
                "https://www.example.com/app/img/i32.png?v=1&x=2",
                "https://cdn.example.net/touch.png",
                "https://www.example.com/favicon.ico",
                "https://static.example.com/i16.png",
            ]
        );
    }

    #[test]
    fn asks_only_named_https_sites() {
        assert_eq!(https_authority("https://User@GitHub.com/login").as_deref(), Some("github.com"));
        assert_eq!(https_authority("https://example.com:8443/x").as_deref(), Some("example.com:8443"));
        assert!(https_authority("http://example.com").is_none());
        assert!(https_authority("https://192.168.1.1").is_none());
        assert!(https_authority("https://router").is_none());
        assert!(https_authority("https://nas.local").is_none());
        assert!(https_authority("https://[::1]/").is_none());
    }

    #[test]
    fn reads_data_icons() {
        assert_eq!(decode_data("image/png;base64,AAEC").unwrap(), vec![0, 1, 2]);
        assert!(decode_data("image/png,AAEC").is_none());
    }

    #[test]
    fn reads_the_app_store_artwork() {
        let answer = br#"{"resultCount":1,"results":[{"kind":"software","bundleId":"com.example.app",
            "artworkUrl60":"https://is1-ssl.mzstatic.com/image/thumb/a/60x60bb.jpg",
            "artworkUrl100":"https://is1-ssl.mzstatic.com/image/thumb/a/100x100bb.jpg",
            "artworkUrl512":"https://is1-ssl.mzstatic.com/image/thumb/a/512x512bb.jpg"}]}"#;
        assert_eq!(app_store_artwork(answer).as_deref(), Some("https://is1-ssl.mzstatic.com/image/thumb/a/100x100bb.jpg"));
        let only_60 = br#"{"results":[{"artworkUrl100":"http://insecure.example.com/a.jpg","artworkUrl60":"https://cdn.example.com/60.png"}]}"#;
        assert_eq!(app_store_artwork(only_60).as_deref(), Some("https://cdn.example.com/60.png"));
        assert!(app_store_artwork(br#"{"resultCount":0,"results":[]}"#).is_none());
        assert!(app_store_artwork(br#"{"results":[{"artworkUrl100":42}]}"#).is_none());
        assert!(app_store_artwork(b"<html>not json</html>").is_none());
        // Bundle ids that could alter the query are never sent.
        assert!(app_store("com.example&country=tr", |_| Some(())).is_none());
        assert!(app_store("", |_| Some(())).is_none());
    }

    /// Needs the network: `cargo test -p keycove-drive -- --ignored`.
    #[test]
    #[ignore]
    fn fetches_a_real_icon() {
        let bytes = fetch("https://github.com/login", |bytes| (bytes.len() > 100).then(|| bytes.to_vec()));
        assert!(bytes.is_some());
    }
}
