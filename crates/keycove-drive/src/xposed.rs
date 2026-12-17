//! XposedOrNot's breach analytics, asked about one email address at a time. Unlike the password
//! check, the address itself is sent: the service has no hashed lookup for emails. Its free tier
//! allows 2 requests a second, 25 an hour and 100 a day for each IP, so callers pace themselves
//! ([`PAUSE`]) and stop at [`Error::Limited`]. Its terms ask that the data be credited to it.

use crate::{agent, urlencode};
use keycove_core::emails::{Breach, parse_breaches};
use keycove_i18n::{t, tr};
use std::time::Duration;

const ANALYTICS: &str = "https://api.xposedornot.com/v1/breach-analytics?email=";

/// How long to wait between two addresses, to stay under 2 requests a second.
pub const PAUSE: Duration = Duration::from_millis(700);

#[derive(Debug)]
pub enum Error {
    /// No connection, or no answer.
    Offline(String),
    /// Too many checks for now; try again after this many seconds (when the service said).
    Limited(Option<u64>),
    /// The service answered with something else than breach data.
    Unreadable(u16),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Offline(reason) => f.write_str(&tr!("Couldn’t reach XposedOrNot ({reason})", reason)),
            Error::Limited(Some(seconds)) => {
                f.write_str(&tr!("XposedOrNot’s limit was reached. Try again in {minutes} min.", minutes = seconds.div_ceil(60).max(1)))
            }
            Error::Limited(None) => f.write_str(t("XposedOrNot’s limit was reached. Try again later.")),
            Error::Unreadable(status) => f.write_str(&tr!("XposedOrNot answered with an error ({status})", status)),
        }
    }
}

impl std::error::Error for Error {}

/// The breaches `email` appears in, newest first; empty when none.
pub fn breaches(email: &str) -> Result<Vec<Breach>, Error> {
    let mut response = agent()
        .get(format!("{ANALYTICS}{}", urlencode(email.trim())))
        .header("Accept", "application/json")
        .call()
        .map_err(|error| Error::Offline(error.to_string()))?;
    let status = response.status().as_u16();
    let retry_after = response
        .headers()
        .get("Retry-After")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    let body = response
        .body_mut()
        .with_config()
        .limit(4 * 1024 * 1024)
        .read_to_string()
        .map_err(|error| Error::Offline(error.to_string()))?;
    if status == 429 {
        let in_body = serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|value| value.get("retry_after").and_then(serde_json::Value::as_u64));
        return Err(Error::Limited(retry_after.or(in_body)));
    }
    // 404 is how it says "no data found".
    if status == 404 {
        return Ok(Vec::new());
    }
    if !(200..300).contains(&status) {
        return Err(Error::Unreadable(status));
    }
    parse_breaches(&body).ok_or(Error::Unreadable(status))
}
