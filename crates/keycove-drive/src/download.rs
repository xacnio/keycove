// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Plain HTTPS downloads for the desktop's updates: the small manifest, then the update itself.
//! Blocking calls; the caller checks what it got (size, hash, signature).

use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

/// `body`: at most this long for the whole body, so a server can't hold a download open forever.
fn agent(body: Duration) -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::WebPki)
        .unversioned_rustls_crypto_provider(crate::crypto())
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        // GitHub's release files redirect to its file host.
        .max_redirects(6)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(body))
        .user_agent("Keycove")
        .build()
        .into()
}

/// The body, at most `limit` bytes. `Ok(None)` when the server has no such file (404).
pub fn fetch(url: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
    let mut response = agent(Duration::from_secs(60)).get(url).call().map_err(|error| error.to_string())?;
    let status = response.status();
    if status == 404 {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(format!("HTTP {status}"));
    }
    let mut body = Vec::new();
    response.body_mut().as_reader().take(limit + 1).read_to_end(&mut body).map_err(|error| error.to_string())?;
    if body.len() as u64 > limit {
        return Err("too large".to_owned());
    }
    Ok(Some(body))
}

/// Writes the file at `url` to `to`, at most `limit` bytes, telling `progress` the bytes so far.
pub fn save(url: &str, to: &Path, limit: u64, progress: &mut dyn FnMut(u64)) -> Result<(), String> {
    let mut response = agent(Duration::from_secs(60 * 60)).get(url).call().map_err(|error| error.to_string())?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("HTTP {status}"));
    }
    let mut reader = response.body_mut().with_config().limit(limit).reader();
    let mut file = std::fs::File::create(to).map_err(|error| error.to_string())?;
    let mut buffer = vec![0; 64 * 1024];
    let mut done = 0u64;
    loop {
        let read = reader.read(&mut buffer).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read]).map_err(|error| error.to_string())?;
        done += read as u64;
        progress(done);
    }
    file.sync_all().map_err(|error| error.to_string())
}
