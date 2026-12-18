//! The one-shot local web server a browser sign-in comes back to (RFC 8252's loopback redirect).
//!
//! It answers every request, takes the first one the caller accepts and ignores the rest: a
//! favicon, another local program guessing the port, a redirect meant for someone else.

use crate::AuthError;
use keycove_sync::Provider;
use keycove_i18n::{t, tr};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// How long a sign-in may take in the browser.
pub(crate) const WAIT: Duration = Duration::from_secs(300);

/// What a redirect's query string means to the sign-in.
pub(crate) enum Answer<T> {
    /// Not ours: answered and ignored.
    Ignore,
    /// The browser came back; the page says whether it worked.
    Done(Result<T, AuthError>),
}

/// A listener on `address` (`127.0.0.1:0` for any free port), ready for [`wait`].
pub(crate) fn listen(address: &str) -> Result<TcpListener, AuthError> {
    let failed = |error: std::io::Error| AuthError::Failed(error.to_string());
    let listener = TcpListener::bind(address).map_err(failed)?;
    listener.set_nonblocking(true).map_err(failed)?;
    Ok(listener)
}

/// Serves `listener` until `answer` takes a `GET` on `path`, `cancel` is set, or [`WAIT`] passes.
pub(crate) fn wait<T>(
    listener: &TcpListener,
    path: &str,
    provider: Provider,
    cancel: &AtomicBool,
    mut answer: impl FnMut(&str) -> Answer<T>,
) -> Result<T, AuthError> {
    let deadline = Instant::now() + WAIT;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(AuthError::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(AuthError::TimedOut);
        }
        let mut stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(150));
                continue;
            }
            Err(error) => return Err(AuthError::Failed(error.to_string())),
        };
        let Some(query) = read_query(&mut stream, path) else {
            respond(&mut stream, "404 Not Found", "");
            continue;
        };
        match answer(&query) {
            Answer::Ignore => respond(&mut stream, "400 Bad Request", ""),
            Answer::Done(result) => {
                respond(&mut stream, "200 OK", &result_page(provider, result.is_ok()));
                return result;
            }
        }
    }
}

/// The query string of a `GET` on `path`; `None` for anything else.
fn read_query(stream: &mut TcpStream, path: &str) -> Option<Zeroizing<String>> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    let mut buffer = Zeroizing::new(vec![0u8; 8192]);
    let mut filled = 0;
    while filled < buffer.len() {
        let read = stream.read(&mut buffer[filled..]).ok()?;
        if read == 0 {
            break;
        }
        filled += read;
        if buffer[..filled].windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
    }
    let request = std::str::from_utf8(&buffer[..filled]).ok()?;
    let target = request.lines().next()?.strip_prefix("GET ")?.split(' ').next()?;
    let (found, query) = target.split_once('?')?;
    (found == path).then(|| Zeroizing::new(query.to_owned()))
}

/// The value of `key` in a query string, decoded.
pub(crate) fn param(query: &str, key: &str) -> Option<Zeroizing<String>> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(found, _)| *found == key)
        .map(|(_, value)| Zeroizing::new(urldecode(value)))
}

fn respond(stream: &mut TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
}

fn result_page(provider: Provider, connected: bool) -> String {
    let (heading, message) = if connected {
        (
            tr!("Keycove is connected to {provider}", provider = provider.name()),
            t("You can close this tab and return to Keycove."),
        )
    } else {
        (t("Connection failed").to_owned(), t("Return to Keycove to try again."))
    };
    let (state, badge) = if connected {
        ("ok", r##"<svg viewBox="0 0 16 16"><path d="M3 8.5l3 3 7-7" fill="none" stroke="#fff" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/></svg>"##)
    } else {
        ("failed", r##"<svg viewBox="0 0 16 16"><path d="M4 4l8 8M12 4l-8 8" fill="none" stroke="#fff" stroke-width="2.4" stroke-linecap="round"/></svg>"##)
    };
    include_str!("result_page.html")
        .replace("{lang}", keycove_i18n::current().code())
        .replace("{state}", state)
        .replace("{badge}", badge)
        .replace("{heading}", &escape(&heading))
        .replace("{message}", &escape(message))
}

/// Makes text safe to put between HTML tags.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub(crate) fn urldecode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = |at: usize| bytes.get(at).and_then(|byte| (*byte as char).to_digit(16));
        match bytes[index] {
            b'%' => match (hex(index + 1), hex(index + 2)) {
                (Some(high), Some(low)) => {
                    out.push((high * 16 + low) as u8);
                    index += 3;
                    continue;
                }
                _ => out.push(b'%'),
            },
            b'+' => out.push(b' '),
            byte => out.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Sends each request to `port` in turn, reading every answer, on another thread.
    pub(crate) fn send(port: u16, requests: Vec<String>) -> std::thread::JoinHandle<Vec<String>> {
        std::thread::spawn(move || {
            requests
                .into_iter()
                .map(|request| {
                    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
                    stream.write_all(request.as_bytes()).unwrap();
                    let mut reply = String::new();
                    let _ = stream.read_to_string(&mut reply);
                    reply
                })
                .collect()
        })
    }

    #[test]
    fn decodes_redirect_values() {
        assert_eq!(urldecode("4%2F0Ab_cd"), "4/0Ab_cd");
        assert_eq!(urldecode("a+b%"), "a b%");
        assert_eq!(urldecode("%zz"), "%zz");
        assert_eq!(param("a=1&b=x%2By", "b").unwrap().as_str(), "x+y");
        assert!(param("a=1", "b").is_none());
    }

    #[test]
    fn answers_only_the_right_path() {
        let listener = listen("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let sender = send(
            port,
            vec!["GET /other?x=1 HTTP/1.1\r\n\r\n".into(), "GET /here?x=2 HTTP/1.1\r\n\r\n".into()],
        );
        let got = wait(&listener, "/here", Provider::ICloud, &AtomicBool::new(false), |query| {
            Answer::Done(param(query, "x").map(|x| x.to_string()).ok_or(AuthError::Denied))
        });
        assert_eq!(got.unwrap(), "2");
        let replies = sender.join().unwrap();
        assert!(replies[0].starts_with("HTTP/1.1 404"));
        assert!(replies[1].starts_with("HTTP/1.1 200") && replies[1].contains("iCloud"));
    }
}
