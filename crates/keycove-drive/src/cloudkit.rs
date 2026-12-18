//! iCloud through CloudKit Web Services, for every platform without Apple's CloudKit framework.
//!
//! Each file is one `KCFile` record in the person's private database, default zone: its
//! `recordName` and `name` field are the file name, its `data` asset the sealed bytes (see
//! `docs/sync.md`). Apple holds ciphertext only.
//!
//! Sign-in is Apple's web sign-in: the browser shows Apple's page and comes back to a one-shot
//! local server with a web auth token, which is the whole session. Apple hands out a fresh token
//! with every answer; the newest one is kept, and the app saves it again when it changed.

use crate::loopback::{self, Answer, param};
use crate::{AuthError, agent, body, unmask, urlencode};
use keycove_core::SecretString;
use keycove_sync::{Error, Provider, RemoteFile, Result, Store};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use zeroize::Zeroizing;

const HOST: &str = "https://api.apple-cloudkit.com/database/1";
const CONTAINER: &str = "iCloud.dev.xacnio.keycove";
const RECORD_TYPE: &str = "KCFile";
/// Where Apple sends the browser after sign-in: the API token's callback,
/// `http://localhost:53682/cloudkit`.
const CALLBACK: &str = "127.0.0.1:53682";
const CALLBACK_PATH: &str = "/cloudkit";
/// Apple's header carrying the next web auth token.
const NEXT_TOKEN: &str = "X-Apple-CloudKit-Web-Auth-Token";

/// Whether this build carries a CloudKit API token.
pub(crate) fn configured() -> bool {
    !crate::CLOUDKIT_TOKEN_MASKED.is_empty()
}

fn api_token() -> Zeroizing<String> {
    unmask(&crate::CLOUDKIT_TOKEN_PAD, &crate::CLOUDKIT_TOKEN_MASKED)
}

/// What the app keeps between runs: the web auth token.
#[derive(Serialize, Deserialize)]
struct Session {
    token: SecretString,
}

/// A signed-in iCloud account.
pub struct CloudKit {
    session: Session,
    agent: ureq::Agent,
    /// Set when Apple handed out a new token, so the caller can store it.
    changed: bool,
}

/// Signs in to iCloud. `open_browser` gets Apple's sign-in page; the call then blocks until the
/// browser comes back with a token that works, `cancel` is set, or five minutes pass.
pub fn authorize(open_browser: impl FnOnce(String), cancel: &AtomicBool) -> std::result::Result<CloudKit, AuthError> {
    let sign_in = SignIn::start()?;
    open_browser(sign_in.page().to_owned());
    sign_in.finish(cancel)
}

/// An iCloud sign-in under way: Apple's page to show, and the local server on
/// `127.0.0.1:53682` the browser comes back to. Dropping it stops the server.
pub struct SignIn {
    listener: TcpListener,
    page: String,
}

impl SignIn {
    /// Starts the local server and asks Apple for its sign-in page. Blocks for the request.
    pub fn start() -> std::result::Result<SignIn, AuthError> {
        if !configured() {
            return Err(AuthError::NotConfigured(Provider::ICloud));
        }
        // Listening before the browser opens, so the redirect can't arrive first.
        let listener = loopback::listen(CALLBACK)?;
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
            Ok(Redirect { redirect: Some(page) }) if status == 421 => Ok(SignIn { listener, page }),
            _ => Err(api_error(status, &body).into()),
        }
    }

    /// Apple's sign-in page, to open in a browser.
    pub fn page(&self) -> &str {
        &self.page
    }

    /// Blocks until the browser comes back with a token that works, `cancel` is set, or five
    /// minutes pass.
    pub fn finish(&self, cancel: &AtomicBool) -> std::result::Result<CloudKit, AuthError> {
        loopback::wait(&self.listener, CALLBACK_PATH, Provider::ICloud, cancel, |query| {
            let Some(token) = param(query, "ckWebAuthToken").filter(|token| !token.is_empty()) else {
                return Answer::Ignore;
            };
            let mut store = CloudKit::new(SecretString::new(&token));
            match store.get("/private/users/current") {
                Ok(_) => Answer::Done(Ok(store)),
                // Not a token Apple knows: someone else's request, keep waiting.
                Err(Error::SignedOut(_)) => Answer::Ignore,
                Err(error) => Answer::Done(Err(error.into())),
            }
        })
    }
}

/// An endpoint's URL, with the API token and, once signed in, the web auth token.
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

/// CloudKit's error codes and the HTTP status each comes with.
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

/// An error answer (or a failed record), as [`Error`].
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

/// A page of records from `records/query`, `records/lookup` or `records/modify`.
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

/// The only record of a lookup or modify answer, checked.
fn single(body: &[u8]) -> Result<Record> {
    let records: Records = parse(body)?;
    records
        .records
        .into_iter()
        .next()
        .ok_or_else(|| Error::Api(Provider::ICloud, 200, "no record".into()))?
        .checked()
}

/// Unix milliseconds as `2026-12-18T03:21:56.599Z`, like Drive writes its times.
fn rfc3339_ms(ms: i64) -> String {
    let (days, ms_of_day) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    // Howard Hinnant's civil_from_days: days since 1970-01-01 to a proleptic Gregorian date.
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
        Self { session: Session { token }, agent: agent(), changed: false }
    }

    /// The account a session [`Store::session`] gave earlier.
    pub fn from_session(bytes: &[u8]) -> Option<Self> {
        let session: Session = serde_json::from_slice(bytes).ok()?;
        (!session.token.is_empty()).then(|| Self::new(session.token))
    }

    /// The account from a bare web auth token, as apps kept it before the session held more.
    pub fn from_token(token: &str) -> Option<Self> {
        (!token.is_empty()).then(|| Self::new(SecretString::new(token)))
    }

    /// Sends a signed-in request, keeps the token Apple hands back and reads the answer.
    fn send(
        &mut self,
        request: impl FnOnce(&ureq::Agent, &str) -> std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>,
        path: &str,
    ) -> Result<Vec<u8>> {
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

    /// Puts `bytes` in Apple's asset store and returns the receipt a record's `data` field takes.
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

    fn list(&mut self, prefix: &str) -> Result<Vec<RemoteFile>> {
        let mut files = Vec::new();
        let mut marker: Option<String> = None;
        // CloudKit caps a BEGINS_WITH filter value at 30 characters, but our prefix is
        // `kc-<32 hex vault id>-` (36). Query with the first 30 (still unique to this vault) and
        // keep only the records whose name matches the full prefix below.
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

    /// The record is named after the file, so `existing` is the same record either way.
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

    /// Apple offers a web app no way to withdraw a token; forgetting it ends the session here.
    fn disconnect(self: Box<Self>) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loopback::tests::send;

    #[test]
    fn formats_times_like_drive() {
        assert_eq!(rfc3339_ms(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(rfc3339_ms(1_797_564_116_599), "2026-12-18T03:21:56.599Z");
        assert_eq!(rfc3339_ms(951_782_400_000), "2000-02-29T00:00:00.000Z");
        assert_eq!(rfc3339_ms(4_102_444_799_999), "2099-12-31T23:59:59.999Z");
        assert_eq!(rfc3339_ms(-1), "1969-12-31T23:59:59.999Z");
        // Text order is time order.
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
        // The message names the provider.
        let text = api_error(500, br#"{"serverErrorCode":"INTERNAL_ERROR"}"#).to_string();
        assert!(text.contains("iCloud") && !text.contains("Google"));
    }

    #[test]
    fn sessions_round_trip() {
        let store = CloudKit::new(SecretString::new("a+b/c=="));
        let back = CloudKit::from_session(&store.session()).unwrap();
        assert_eq!(back.session.token.expose(), "a+b/c==");
        assert!(CloudKit::from_session(br#"{"token":""}"#).is_none());
        assert_eq!(CloudKit::from_token("a+b/c==").unwrap().session(), store.session());
        assert!(CloudKit::from_token("").is_none());
        assert!(url("/p", Some("a+b/c==")).ends_with("&ckWebAuthToken=a%2Bb%2Fc%3D%3D"));
    }

    #[test]
    fn callback_takes_the_token_from_its_own_path() {
        let listener = loopback::listen("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let sender = send(
            port,
            vec![
                "GET /favicon.ico HTTP/1.1\r\n\r\n".into(),
                "GET /?ckWebAuthToken=wrong-path HTTP/1.1\r\n\r\n".into(),
                "GET /cloudkit?other=1 HTTP/1.1\r\n\r\n".into(),
                "GET /cloudkit?ckWebAuthToken=12_a%2Bb%2F%3D%3D HTTP/1.1\r\nHost: localhost:53682\r\n\r\n".into(),
            ],
        );
        let token = loopback::wait(&listener, CALLBACK_PATH, Provider::ICloud, &AtomicBool::new(false), |query| {
            match param(query, "ckWebAuthToken") {
                Some(token) => Answer::Done(Ok(token)),
                None => Answer::Ignore,
            }
        })
        .unwrap();
        assert_eq!(token.as_str(), "12_a+b/==");
        let replies = sender.join().unwrap();
        assert!(replies[2].starts_with("HTTP/1.1 400"));
        assert!(replies[3].contains("Keycove is connected to iCloud"));
    }

    /// A round trip against the real service, with a web auth token from a file:
    /// `KEYCOVE_CLOUDKIT_SESSION=<path> cargo test -p keycove-drive -- --ignored live_round_trip`.
    #[test]
    #[ignore]
    fn live_round_trip() {
        let path = std::env::var("KEYCOVE_CLOUDKIT_SESSION").expect("KEYCOVE_CLOUDKIT_SESSION");
        let token = std::fs::read_to_string(path).unwrap();
        let mut store = CloudKit::new(SecretString::new(token.trim()));
        // Queries read an index that trails writes by a few seconds.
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
