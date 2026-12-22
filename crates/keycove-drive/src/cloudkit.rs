// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! iCloud via CloudKit Web Services: one `KCFile` record per file in the private default zone.
//! Apple rotates the web auth token on every response; the newest one is kept.

use crate::loopback::{WAIT, param};
use crate::{AuthError, agent, body, urlencode};
use keycove_core::SecretString;
use keycove_sync::{Error, Provider, RemoteFile, Result, Store};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const HOST: &str = "https://api.apple-cloudkit.com/database/1";
const CONTAINER: &str = "iCloud.dev.xacnio.keycove";
const RECORD_TYPE: &str = "KCFile";
/// The API token's sign-in callback: after sign-in Apple sends the browser to
/// `cloudkit-icloud.dev.xacnio.keycove://cloudkit/?ckWebAuthToken=…`, and the system hands that link
/// to Keycove, which passes it to [`deliver`]. No web page sits in between.
pub const SCHEME: &str = "cloudkit-icloud.dev.xacnio.keycove";
const NEXT_TOKEN: &str = "X-Apple-CloudKit-Web-Auth-Token";

pub(crate) fn configured() -> bool {
    crate::CLOUDKIT_TOKEN.1 != 0
}

pub(crate) fn api_token() -> Zeroizing<String> {
    crate::reveal(crate::CLOUDKIT_TOKEN)
}

#[derive(Serialize, Deserialize)]
struct Session {
    token: SecretString,
    /// The account's `userRecordName`, known for sessions made since it was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    user: Option<String>,
}

pub struct CloudKit {
    session: Session,
    agent: ureq::Agent,
    /// Apple issued a new token; the caller should store it.
    changed: bool,
    /// Set when a link for another account followed this sign-in (see [`deliver`]).
    other_account: Option<Arc<AtomicBool>>,
}

/// Blocks until a working token arrives, `cancel` is set, or five minutes pass.
pub fn authorize(open_browser: impl FnOnce(String), cancel: &AtomicBool) -> std::result::Result<CloudKit, AuthError> {
    let sign_in = SignIn::start()?;
    open_browser(sign_in.page().to_owned());
    sign_in.finish(cancel)
}

/// The sign-in waiting for Apple's redirect. Links arriving at any other time are dropped, and a
/// newer sign-in takes the place of an older one.
static WAITING: Mutex<Option<(u64, mpsc::Sender<Zeroizing<String>>)>> = Mutex::new(None);
static NEXT_SIGN_IN: AtomicU64 = AtomicU64::new(1);

/// The query of Apple's redirect to this app, if `link` is one.
fn redirect_query(link: &str) -> Option<Zeroizing<String>> {
    let link = link.trim();
    let scheme = link.get(..SCHEME.len()).filter(|scheme| scheme.eq_ignore_ascii_case(SCHEME))?;
    let rest = link[scheme.len()..].strip_prefix("://")?;
    let query = rest.split_once('?')?.1.split('#').next()?;
    Some(Zeroizing::new(query.to_owned()))
}

/// Whether `link` is Apple's sign-in redirect to Keycove.
pub fn is_redirect(link: &str) -> bool {
    redirect_query(link).is_some()
}

/// The last finished sign-in, watched for a while: in an attack someone else's link arrives while
/// the user is still signing in, so the user's own link follows, and the other way round.
struct Finished {
    user: String,
    until: Instant,
    other_account: Arc<AtomicBool>,
}

static FINISHED: Mutex<Option<Finished>> = Mutex::new(None);

/// Hands Apple's redirect to the sign-in in progress. Just after one finished, a link for a
/// different account stops that session instead. False when `link` isn't one or nothing waits.
pub fn deliver(link: &str) -> bool {
    let Some(query) = redirect_query(link) else {
        return false;
    };
    {
        let waiting = WAITING.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, sender)) = waiting.as_ref()
            && sender.send(query.clone()).is_ok()
        {
            return true;
        }
    }
    let finished = FINISHED.lock().unwrap_or_else(PoisonError::into_inner);
    // The flag outlives a lock: a session read back from disk picks it up ([`watched`]).
    let Some(finished) = finished.as_ref().filter(|finished| Instant::now() < finished.until) else {
        return false;
    };
    let (user, other_account) = (finished.user.clone(), finished.other_account.clone());
    // Blocking request; callers may be on a UI thread.
    std::thread::spawn(move || {
        if let Some(arrived) = account_of(&query)
            && arrived != user
        {
            other_account.store(true, Ordering::Relaxed);
        }
    });
    true
}

/// The flag of the sign-in `user`'s session came from, while a link for another account may still
/// come or once one did.
fn watched(user: Option<&str>) -> Option<Arc<AtomicBool>> {
    let finished = FINISHED.lock().unwrap_or_else(PoisonError::into_inner);
    finished
        .as_ref()
        .filter(|finished| Some(finished.user.as_str()) == user)
        .filter(|finished| Instant::now() < finished.until || finished.other_account.load(Ordering::Relaxed))
        .map(|finished| finished.other_account.clone())
}

/// The account a redirect's token belongs to; `None` if CloudKit doesn't take the token.
fn account_of(query: &str) -> Option<String> {
    let token = param(query, "ckWebAuthToken").filter(|token| !token.is_empty())?;
    let mut store = CloudKit::new(SecretString::new(&token));
    user_record_name(&store.get("/private/users/current").ok()?)
}

fn user_record_name(body: &[u8]) -> Option<String> {
    #[derive(Deserialize)]
    struct User {
        #[serde(rename = "userRecordName")]
        name: Option<String>,
    }
    serde_json::from_slice::<User>(body).ok()?.name.filter(|name| !name.is_empty())
}

/// This sign-in's place in [`WAITING`], given up when dropped.
struct Inbox {
    id: u64,
    /// Behind a lock so a sign-in can be shared between threads.
    links: Mutex<mpsc::Receiver<Zeroizing<String>>>,
}

impl Inbox {
    fn open() -> Self {
        let id = NEXT_SIGN_IN.fetch_add(1, Ordering::Relaxed);
        let (sender, links) = mpsc::channel();
        *WAITING.lock().unwrap_or_else(PoisonError::into_inner) = Some((id, sender));
        Inbox { id, links: Mutex::new(links) }
    }

    /// The next redirect's query, until `cancel` is set, `deadline` passes or a newer sign-in starts.
    fn next(&self, cancel: &AtomicBool, deadline: Instant) -> std::result::Result<Zeroizing<String>, AuthError> {
        let links = self.links.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(AuthError::Cancelled);
            }
            if Instant::now() >= deadline {
                return Err(AuthError::TimedOut);
            }
            match links.recv_timeout(Duration::from_millis(150)) {
                Ok(query) => return Ok(query),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(AuthError::Cancelled),
            }
        }
    }
}

impl Drop for Inbox {
    fn drop(&mut self) {
        let mut waiting = WAITING.lock().unwrap_or_else(PoisonError::into_inner);
        if waiting.as_ref().is_some_and(|(id, _)| *id == self.id) {
            *waiting = None;
        }
    }
}

/// Apple can't carry a state of ours through the redirect, so a link counts only while this sign-in
/// waits (five minutes at most), only with a token CloudKit accepts, and only once. Dropping it
/// stops listening.
pub struct SignIn {
    page: String,
    inbox: Inbox,
}

impl SignIn {
    /// Blocks for the request.
    pub fn start() -> std::result::Result<SignIn, AuthError> {
        if !configured() {
            return Err(AuthError::NotConfigured(Provider::ICloud));
        }
        // Waiting before the browser opens, so the redirect can't arrive first.
        let inbox = Inbox::open();
        let (status, body) = agent()
            .get(url("/private/users/current", None))
            .call()
            .and_then(body)
            .map_err(|error| AuthError::from(offline(error)))?;
        #[derive(Deserialize)]
        struct Redirect {
            #[serde(rename = "redirectURL")]
            redirect: Option<String>,
        }
        match serde_json::from_slice::<Redirect>(&body) {
            Ok(Redirect { redirect: Some(page) }) if status == 421 && is_apple_page(&page) => Ok(SignIn { page, inbox }),
            _ => Err(api_error(status, &body).into()),
        }
    }

    pub fn page(&self) -> &str {
        &self.page
    }

    /// Blocks until a working token arrives, `cancel` is set, or five minutes pass.
    pub fn finish(&self, cancel: &AtomicBool) -> std::result::Result<CloudKit, AuthError> {
        let deadline = Instant::now() + WAIT;
        loop {
            let query = self.inbox.next(cancel, deadline)?;
            let Some(token) = param(&query, "ckWebAuthToken").filter(|token| !token.is_empty()) else {
                continue;
            };
            let mut store = CloudKit::new(SecretString::new(&token));
            match store.get("/private/users/current") {
                Ok(body) => {
                    // An account that can't be told apart from another is no sign-in to trust.
                    let Some(user) = user_record_name(&body) else {
                        continue;
                    };
                    store.session.user = Some(user.clone());
                    let other_account = Arc::new(AtomicBool::new(false));
                    store.other_account = Some(other_account.clone());
                    *FINISHED.lock().unwrap_or_else(PoisonError::into_inner) =
                        Some(Finished { user, until: Instant::now() + WAIT, other_account });
                    return Ok(store);
                }
                // Not a token CloudKit knows: keep waiting for Apple's.
                Err(Error::SignedOut(_)) => {}
                // Too many requests says nothing about the token; every other refusal is about it.
                Err(Error::Api(_, status, _)) if (400..500).contains(&status) && status != 429 => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
}

/// Apple's own sign-in page, over https.
fn is_apple_page(page: &str) -> bool {
    let Some(rest) = page.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    !host.contains(['@', ':']) && (host == "apple.com" || host.ends_with(".apple.com"))
}

fn url(path: &str, token: Option<&str>) -> String {
    let mut url = format!(
        "{HOST}/{CONTAINER}/{}{path}?ckAPIToken={}",
        crate::CLOUDKIT_ENV,
        urlencode(&api_token())
    );
    if let Some(token) = token {
        url.push_str("&ckWebAuthToken=");
        url.push_str(&urlencode(token));
    }
    url
}

fn offline(error: impl std::fmt::Display) -> Error {
    Error::Offline(Provider::ICloud, error.to_string())
}

fn status_of(code: &str) -> u16 {
    match code {
        "ACCESS_DENIED" => 403,
        "AUTHENTICATION_FAILED" => 401,
        "CONFLICT" | "EXISTS" => 409,
        "NOT_FOUND" | "ZONE_NOT_FOUND" => 404,
        "QUOTA_EXCEEDED" => 413,
        "THROTTLED" => 429,
        "INTERNAL_ERROR" => 500,
        "TRY_AGAIN_LATER" => 503,
        _ => 400,
    }
}

fn failure(status: u16, code: Option<&str>, reason: Option<&str>) -> Error {
    if status == 421 || code == Some("AUTHENTICATION_REQUIRED") {
        return Error::SignedOut(Provider::ICloud);
    }
    let message = match (code, reason) {
        (Some(code), Some(reason)) if !reason.is_empty() => format!("{code}: {reason}"),
        (Some(code), _) => code.to_owned(),
        (None, Some(reason)) => reason.to_owned(),
        (None, None) => String::new(),
    };
    let status = if (200..300).contains(&status) { code.map_or(400, status_of) } else { status };
    Error::Api(Provider::ICloud, status, message)
}

fn api_error(status: u16, body: &[u8]) -> Error {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(rename = "serverErrorCode")]
        code: Option<String>,
        reason: Option<String>,
    }
    match serde_json::from_slice::<Answer>(body) {
        Ok(answer) => failure(status, answer.code.as_deref(), answer.reason.as_deref()),
        Err(_) => {
            let text: String = String::from_utf8_lossy(body).chars().take(200).collect();
            failure(status, None, Some(&text))
        }
    }
}

#[derive(Deserialize)]
struct Records {
    #[serde(default)]
    records: Vec<Record>,
    #[serde(rename = "continuationMarker")]
    more: Option<String>,
}

#[derive(Deserialize)]
struct Record {
    #[serde(rename = "recordName", default)]
    record_name: String,
    #[serde(default)]
    fields: Fields,
    modified: Option<Stamp>,
    #[serde(rename = "serverErrorCode")]
    error: Option<String>,
    reason: Option<String>,
}

#[derive(Deserialize, Default)]
struct Fields {
    name: Option<Field<String>>,
    data: Option<Field<Asset>>,
}

#[derive(Deserialize)]
struct Field<T> {
    value: T,
}

#[derive(Deserialize)]
struct Asset {
    #[serde(rename = "downloadURL")]
    download: Option<String>,
    #[serde(default)]
    size: u64,
}

#[derive(Deserialize)]
struct Stamp {
    /// Unix milliseconds.
    timestamp: i64,
}

impl Record {
    /// The record, or the error CloudKit put in its place.
    fn checked(self) -> Result<Self> {
        match &self.error {
            Some(code) => Err(failure(200, Some(code), self.reason.as_deref())),
            None => Ok(self),
        }
    }

    fn name(&self) -> &str {
        self.fields.name.as_ref().map_or(&self.record_name, |name| &name.value)
    }

    fn file(&self) -> RemoteFile {
        RemoteFile {
            id: self.record_name.clone(),
            name: self.name().to_owned(),
            modified: self.modified.as_ref().map(|stamp| rfc3339_ms(stamp.timestamp)).unwrap_or_default(),
            size: self.fields.data.as_ref().map_or(0, |data| data.value.size),
        }
    }
}

fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body).map_err(offline)
}

fn single(body: &[u8]) -> Result<Record> {
    let records: Records = parse(body)?;
    records
        .records
        .into_iter()
        .next()
        .ok_or_else(|| Error::Api(Provider::ICloud, 200, "no record".into()))?
        .checked()
}

/// `2026-12-18T03:21:56.599Z`, matching Drive.
fn rfc3339_ms(ms: i64) -> String {
    let (days, ms_of_day) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let (hour, minute, second, milli) =
        (ms_of_day / 3_600_000, ms_of_day / 60_000 % 60, ms_of_day / 1000 % 60, ms_of_day % 1000);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{milli:03}Z")
}

impl CloudKit {
    fn new(token: SecretString) -> Self {
        Self { session: Session { token, user: None }, agent: agent(), changed: false, other_account: None }
    }

    pub fn from_session(bytes: &[u8]) -> Option<Self> {
        let session: Session = serde_json::from_slice(bytes).ok()?;
        (!session.token.is_empty()).then(|| {
            let other_account = watched(session.user.as_deref());
            Self { session, agent: agent(), changed: false, other_account }
        })
    }

    /// Legacy sessions that stored only the web auth token.
    pub fn from_token(token: &str) -> Option<Self> {
        (!token.is_empty()).then(|| Self::new(SecretString::new(token)))
    }

    /// Keeps the token Apple hands back.
    fn send(
        &mut self,
        request: impl FnOnce(&ureq::Agent, &str) -> std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>,
        path: &str,
    ) -> Result<Vec<u8>> {
        if self.other_account.as_ref().is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            // Saved like this, the session can't come back after a restart.
            if !self.session.token.is_empty() {
                self.session = Session { token: SecretString::new(""), user: None };
                self.changed = true;
            }
            return Err(Error::OtherAccount(Provider::ICloud));
        }
        let url = Zeroizing::new(url(path, Some(self.session.token.expose())));
        let response = request(&self.agent, url.as_str()).map_err(offline)?;
        if let Some(next) = response.headers().get(NEXT_TOKEN).and_then(|value| value.to_str().ok())
            && !next.is_empty()
            && next != self.session.token.expose()
        {
            self.session.token = SecretString::new(next);
            self.changed = true;
        }
        let (status, body) = body(response).map_err(offline)?;
        if (200..300).contains(&status) { Ok(body) } else { Err(api_error(status, &body)) }
    }

    fn get(&mut self, path: &str) -> Result<Vec<u8>> {
        self.send(|agent, url| agent.get(url).call(), path)
    }

    fn post(&mut self, path: &str, json: serde_json::Value) -> Result<Vec<u8>> {
        let bytes = serde_json::to_vec(&json).map_err(offline)?;
        self.send(
            |agent, url| agent.post(url).header("Content-Type", "application/json").send(&bytes[..]),
            path,
        )
    }

    /// Returns the receipt for a record's `data` field.
    fn upload_asset(&mut self, bytes: &[u8]) -> Result<serde_json::Value> {
        #[derive(Deserialize)]
        struct Tokens {
            tokens: Vec<Target>,
        }
        #[derive(Deserialize)]
        struct Target {
            url: String,
        }
        #[derive(Deserialize)]
        struct Uploaded {
            #[serde(rename = "singleFile")]
            single_file: serde_json::Value,
        }
        let answer = self.post(
            "/private/assets/upload",
            json!({ "tokens": [{ "recordType": RECORD_TYPE, "fieldName": "data" }] }),
        )?;
        let Tokens { tokens } = parse(&answer)?;
        let target = tokens.into_iter().next().ok_or_else(|| Error::Api(Provider::ICloud, 200, "no upload URL".into()))?;
        let (status, body) = self
            .agent
            .post(&target.url)
            .header("Content-Type", "application/octet-stream")
            .send(bytes)
            .and_then(body)
            .map_err(offline)?;
        if !(200..300).contains(&status) {
            return Err(api_error(status, &body));
        }
        Ok(parse::<Uploaded>(&body)?.single_file)
    }
}

impl Store for CloudKit {
    fn provider(&self) -> Provider {
        Provider::ICloud
    }

    /// Apple doesn't tell a web app who signed in.
    fn account(&self) -> String {
        String::new()
    }

    fn account_id(&self) -> Option<String> {
        self.session.user.clone()
    }

    fn list(&mut self, prefix: &str) -> Result<Vec<RemoteFile>> {
        let mut files = Vec::new();
        let mut marker: Option<String> = None;
        // BEGINS_WITH caps values at 30 chars; `kc-<32 hex>-` is 36. Query 30, filter below.
        let query_prefix: String = prefix.chars().take(30).collect();
        loop {
            let mut request = json!({
                "query": {
                    "recordType": RECORD_TYPE,
                    "filterBy": [{ "fieldName": "name", "comparator": "BEGINS_WITH", "fieldValue": { "value": query_prefix } }],
                },
                "desiredKeys": ["name", "data"],
                "resultsLimit": 200,
            });
            if let Some(marker) = marker {
                request["continuationMarker"] = marker.into();
            }
            let page: Records = parse(&self.post("/private/records/query", request)?)?;
            for record in page.records {
                let record = record.checked()?;
                if record.name().starts_with(prefix) {
                    files.push(record.file());
                }
            }
            match page.more {
                Some(more) => marker = Some(more),
                None => return Ok(files),
            }
        }
    }

    fn download(&mut self, id: &str) -> Result<Vec<u8>> {
        let record = single(&self.post("/private/records/lookup", json!({ "records": [{ "recordName": id }] }))?)?;
        let link = record
            .fields
            .data
            .as_ref()
            .and_then(|data| data.value.download.as_deref())
            .ok_or_else(|| Error::Api(Provider::ICloud, 404, "no data".into()))?
            .replace("${f}", &urlencode(record.name()));
        let (status, body) = self.agent.get(&link).call().and_then(body).map_err(offline)?;
        if (200..300).contains(&status) { Ok(body) } else { Err(api_error(status, &body)) }
    }

    /// Record is named after the file, so `existing` is unused.
    fn upload(&mut self, name: &str, _existing: Option<&str>, bytes: &[u8]) -> Result<RemoteFile> {
        let asset = self.upload_asset(bytes)?;
        let operation = json!({
            "operationType": "forceReplace",
            "record": {
                "recordName": name,
                "recordType": RECORD_TYPE,
                "fields": { "name": { "value": name }, "data": { "value": asset } },
            },
        });
        let record = single(&self.post("/private/records/modify", json!({ "operations": [operation] }))?)?;
        let mut file = record.file();
        if file.size == 0 {
            file.size = bytes.len() as u64;
        }
        Ok(file)
    }

    fn delete(&mut self, id: &str) -> Result<()> {
        let operation = json!({ "operationType": "forceDelete", "record": { "recordName": id } });
        match single(&self.post("/private/records/modify", json!({ "operations": [operation] }))?) {
            Ok(_) | Err(Error::Api(_, 404, _)) => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn take_session_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    fn session(&self) -> Zeroizing<Vec<u8>> {
        Zeroizing::new(serde_json::to_vec(&self.session).unwrap_or_default())
    }

    /// CloudKit Web Services has no way to revoke a web token; forgetting it ends the session here.
    fn disconnect(self: Box<Self>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_times_like_drive() {
        assert_eq!(rfc3339_ms(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(rfc3339_ms(1_797_564_116_599), "2026-12-18T03:21:56.599Z");
        assert_eq!(rfc3339_ms(951_782_400_000), "2000-02-29T00:00:00.000Z");
        assert_eq!(rfc3339_ms(4_102_444_799_999), "2099-12-31T23:59:59.999Z");
        assert_eq!(rfc3339_ms(-1), "1969-12-31T23:59:59.999Z");
        assert!(rfc3339_ms(1_000) < rfc3339_ms(1_001));
    }

    #[test]
    fn reads_query_pages() {
        let page = br#"{"records":[{"recordName":"kc-a-look.kclook","recordType":"KCFile",
            "fields":{"name":{"value":"kc-a-look.kclook","type":"STRING"},
                      "data":{"value":{"fileChecksum":"AZ","size":42,"downloadURL":"https://cvws.icloud-content.com/B/x/${f}?o=1"},"type":"ASSETID"}},
            "pluginFields":{},"recordChangeTag":"m1","created":{"timestamp":1797564000000},
            "modified":{"timestamp":1797564116599,"userRecordName":"_u","deviceID":"2"},"deleted":false}],
            "continuationMarker":"next"}"#;
        let records: Records = parse(page).unwrap();
        assert_eq!(records.more.as_deref(), Some("next"));
        let record = records.records.into_iter().next().unwrap().checked().unwrap();
        assert_eq!(
            record.file(),
            RemoteFile {
                id: "kc-a-look.kclook".into(),
                name: "kc-a-look.kclook".into(),
                modified: "2026-12-18T03:21:56.599Z".into(),
                size: 42,
            }
        );
        assert!(record.fields.data.unwrap().value.download.unwrap().contains("${f}"));
        let last: Records = parse(br#"{"records":[]}"#).unwrap();
        assert!(last.records.is_empty() && last.more.is_none());
    }

    #[test]
    fn reads_record_failures() {
        let missing = br#"{"records":[{"recordName":"kc-x","reason":"Record not found","serverErrorCode":"NOT_FOUND"}]}"#;
        match single(missing).err() {
            Some(Error::Api(Provider::ICloud, 404, message)) => assert_eq!(message, "NOT_FOUND: Record not found"),
            other => panic!("{other:?}"),
        }
        let quota = br#"{"records":[{"recordName":"kc-x","serverErrorCode":"QUOTA_EXCEEDED"}]}"#;
        assert!(matches!(single(quota), Err(Error::Api(_, 413, _))));
        let saved = br#"{"records":[{"recordName":"kc-x","fields":{"name":{"value":"kc-x"},"data":{"value":{"size":7}}},"modified":{"timestamp":0}}]}"#;
        assert_eq!(single(saved).unwrap().file().size, 7);
        assert!(single(br#"{"records":[]}"#).is_err());
    }

    #[test]
    fn reads_error_answers() {
        let signed_out = br#"{"uuid":"u","serverErrorCode":"AUTHENTICATION_REQUIRED","reason":"request needs authorization","redirectURL":"https://idmsa.apple.com/x"}"#;
        assert!(matches!(api_error(421, signed_out), Error::SignedOut(Provider::ICloud)));
        match api_error(400, br#"{"serverErrorCode":"BAD_REQUEST","reason":"Unknown field"}"#) {
            Error::Api(Provider::ICloud, 400, message) => assert_eq!(message, "BAD_REQUEST: Unknown field"),
            other => panic!("{other:?}"),
        }
        assert!(matches!(api_error(503, b"<html>"), Error::Api(_, 503, _)));
        let text = api_error(500, br#"{"serverErrorCode":"INTERNAL_ERROR"}"#).to_string();
        assert!(text.contains("iCloud") && !text.contains("Google"));
    }

    #[test]
    fn sessions_round_trip() {
        let store = CloudKit::new(SecretString::new("a+b/c=="));
        let back = CloudKit::from_session(&store.session()).unwrap();
        assert_eq!(back.session.token.expose(), "a+b/c==");
        assert!(CloudKit::from_session(br#"{"token":""}"#).is_none());
        assert!(back.account_id().is_none() && !String::from_utf8_lossy(&store.session()).contains("user"));
        assert_eq!(CloudKit::from_token("a+b/c==").unwrap().session(), store.session());
        assert!(CloudKit::from_token("").is_none());
        assert!(url("/p", Some("a+b/c==")).ends_with("&ckWebAuthToken=a%2Bb%2Fc%3D%3D"));
    }

    #[test]
    fn takes_apples_redirect_only_while_a_sign_in_waits() {
        let link = "cloudkit-icloud.dev.xacnio.keycove://cloudkit/?ckSession=s&ckWebAuthToken=12_a%2Bb%2F%3D%3D";
        assert!(is_redirect(link) && is_redirect(&link.to_uppercase()));
        assert!(!deliver(link), "nobody waits yet");

        let first = Inbox::open();
        assert!(!deliver("https://evil.example/?ckWebAuthToken=x"));
        assert!(!deliver("cloudkit-icloud.dev.xacnio.keycove.evil://cloudkit/?ckWebAuthToken=x"));
        assert!(!deliver("cloudkit-icloud.dev.xacnio.keycove://cloudkit/"));
        assert!(deliver(link));
        let query = first.next(&AtomicBool::new(false), Instant::now() + WAIT).unwrap();
        assert_eq!(param(&query, "ckWebAuthToken").unwrap().as_str(), "12_a+b/==");

        // A newer sign-in takes over; the older one ends.
        let second = Inbox::open();
        assert!(matches!(first.next(&AtomicBool::new(false), Instant::now() + WAIT), Err(AuthError::Cancelled)));
        drop(first);
        assert!(deliver(link), "the older sign-in leaving doesn't close the newer one");
        assert!(second.next(&AtomicBool::new(false), Instant::now() + WAIT).is_ok());
        assert!(matches!(second.next(&AtomicBool::new(true), Instant::now() + WAIT), Err(AuthError::Cancelled)));
        assert!(matches!(second.next(&AtomicBool::new(false), Instant::now()), Err(AuthError::TimedOut)));
        drop(second);
        assert!(!deliver(link));

        // Just after a sign-in, links are checked against its account; later they're dropped.
        let tokenless = "cloudkit-icloud.dev.xacnio.keycove://cloudkit/?ckSession=s";
        let other_account = Arc::new(AtomicBool::new(false));
        let watch = |until| Some(Finished { user: "_a".into(), until, other_account: other_account.clone() });
        *FINISHED.lock().unwrap() = watch(Instant::now() + WAIT);
        assert!(deliver(tokenless));
        *FINISHED.lock().unwrap() = watch(Instant::now());
        assert!(!deliver(tokenless));
        *FINISHED.lock().unwrap() = None;
        std::thread::sleep(Duration::from_millis(50));
        assert!(!other_account.load(Ordering::Relaxed), "no token, no account: nothing stops");
    }

    #[test]
    fn another_accounts_link_ends_the_session_for_good() {
        let mut store = CloudKit::from_session(br#"{"token":"t","user":"_a"}"#).unwrap();
        assert_eq!(store.account_id().as_deref(), Some("_a"));
        let flag = Arc::new(AtomicBool::new(true));
        store.other_account = Some(flag);
        assert!(matches!(store.list("kc-"), Err(Error::OtherAccount(Provider::ICloud))));
        assert!(store.take_session_changed());
        assert!(CloudKit::from_session(&store.session()).is_none(), "a restart doesn't bring it back");
        assert!(store.account_id().is_none());
        assert!(matches!(store.download("x"), Err(Error::OtherAccount(_))));
        assert!(!store.take_session_changed());
    }

    #[test]
    fn opens_only_apples_sign_in_page() {
        assert!(is_apple_page("https://idmsa.apple.com/IDMSWebAuth/auth?oauth_token=x"));
        assert!(!is_apple_page("http://idmsa.apple.com/x"));
        assert!(!is_apple_page("https://apple.com.evil.example/x"));
        assert!(!is_apple_page("https://evil.example/?x=.apple.com"));
        assert!(!is_apple_page("https://idmsa.apple.com@evil.example/x"));
    }

    /// `KEYCOVE_CLOUDKIT_SESSION=<path> cargo test -p keycove-drive -- --ignored live_round_trip`
    #[test]
    #[ignore]
    fn live_round_trip() {
        let path = std::env::var("KEYCOVE_CLOUDKIT_SESSION").expect("KEYCOVE_CLOUDKIT_SESSION");
        let token = std::fs::read_to_string(path).unwrap();
        let mut store = CloudKit::new(SecretString::new(token.trim()));
        // Query indexes trail writes by a few seconds.
        let list_until = |store: &mut CloudKit, done: &dyn Fn(&[RemoteFile]) -> bool| {
            for _ in 0..30 {
                let files = store.list("kc-test-").unwrap();
                if done(&files) {
                    return files;
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            panic!("the list never caught up");
        };
        for old in store.list("kc-test-").unwrap() {
            store.delete(&old.id).unwrap();
        }
        let tag: u64 = u64::from_le_bytes(keycove_crypto::random_array().unwrap());
        let name = format!("kc-test-{tag:016x}.tmp");
        let first = b"first copy".repeat(100);
        let uploaded = store.upload(&name, None, &first).unwrap();
        assert_eq!((uploaded.id.as_str(), uploaded.name.as_str()), (name.as_str(), name.as_str()));
        let listed = list_until(&mut store, &|files| files.iter().any(|file| file.name == name));
        let found = listed.iter().find(|file| file.name == name).unwrap();
        assert_eq!(found.size, first.len() as u64);
        assert_eq!(found.modified, uploaded.modified);
        assert_eq!(store.download(&found.id).unwrap(), first);
        let second = b"second".to_vec();
        let replaced = store.upload(&name, Some(&found.id), &second).unwrap();
        assert_eq!(replaced.id, found.id);
        assert!(replaced.modified > found.modified, "{} > {}", replaced.modified, found.modified);
        assert_eq!(store.download(&replaced.id).unwrap(), second);
        store.delete(&replaced.id).unwrap();
        store.delete(&replaced.id).unwrap();
        assert!(matches!(store.download(&replaced.id), Err(Error::Api(_, 404, _))));
        list_until(&mut store, &|files| files.is_empty());
        assert!(store.take_session_changed(), "Apple hands out a fresh token");
    }
}
