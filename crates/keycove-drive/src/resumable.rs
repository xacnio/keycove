//! Google Drive's resumable upload, for the files too big to send in one request (attachment
//! blobs up to ~10 MB): a session is opened, the bytes go in 1 MiB pieces, and a piece cut off
//! is sent again from where Drive says it stands.
//!
//! The protocol is kept apart from the network ([`Transport`]) so it can be driven offline.

use keycove_sync::{Error, Provider, Result};

/// Files bigger than this go up in pieces; smaller ones in one request.
pub(crate) const RESUMABLE_OVER: u64 = 4 * 1024 * 1024;
/// One piece. Drive wants a multiple of 256 KiB for every piece but the last.
pub(crate) const CHUNK: u64 = 1024 * 1024;
/// Failures in a row (dropped connections, 5xx) before the upload gives up.
const TRIES: u32 = 4;

/// Whether `len` bytes go up through a resumable session.
pub(crate) fn resumable_for(len: u64) -> bool {
    len > RESUMABLE_OVER
}

/// What Drive answered to one request of the protocol.
pub(crate) struct Answer {
    pub(crate) status: u16,
    /// The `Range` header (`bytes=0-1048575`): what Drive holds so far.
    pub(crate) range: Option<String>,
    /// The `Location` header: the session's address, when one opens.
    pub(crate) location: Option<String>,
    pub(crate) body: Vec<u8>,
}

/// The requests the protocol makes. An `Err` is a request that got no answer
/// ([`Error::Offline`]) or a sign-in that failed.
pub(crate) trait Transport {
    /// Opens a session for the file.
    fn open(&mut self) -> Result<Answer>;
    /// `PUT <session>` with `Content-Range: <range>` and `chunk` as the body.
    fn put(&mut self, session: &str, range: &str, chunk: &[u8]) -> Result<Answer>;
    /// A fresh access token, Drive having refused the one in use.
    fn renew(&mut self) -> Result<()>;
    /// Waits a little before trying again after the `attempt`th failure in a row.
    fn pause(&mut self, attempt: u32);
    /// The error for an answer that isn't one the protocol expects.
    fn refused(&self, answer: Answer) -> Error;
}

/// `Content-Range` for the bytes `start..end` of `total`.
pub(crate) fn content_range(start: u64, end: u64, total: u64) -> String {
    format!("bytes {start}-{}/{total}", end - 1)
}

/// `Content-Range` asking where an upload of `total` bytes stands.
pub(crate) fn status_range(total: u64) -> String {
    format!("bytes */{total}")
}

/// The next byte to send after a `308 Resume Incomplete`: one past the `Range` Drive holds
/// (`bytes=0-1048575` → 1048576), 0 when it holds nothing (no `Range`).
pub(crate) fn next_offset(range: Option<&str>) -> u64 {
    range
        .and_then(|range| range.trim().strip_prefix("bytes="))
        .and_then(|held| held.rsplit_once('-'))
        .and_then(|(_, last)| last.trim().parse::<u64>().ok())
        .map_or(0, |last| last + 1)
}

/// Why a step of the upload stopped.
enum Step {
    /// Done: the file's JSON.
    Done(Vec<u8>),
    /// The session expired: start the whole upload again.
    Expired,
}

/// Uploads `bytes` through a resumable session, telling `progress` the bytes Drive holds after
/// each piece. Returns the body of Drive's last answer (the file's JSON).
pub(crate) fn upload(transport: &mut dyn Transport, bytes: &[u8], progress: &mut dyn FnMut(u64)) -> Result<Vec<u8>> {
    let mut restarted = false;
    loop {
        match session(transport, bytes, progress)? {
            Step::Done(body) => return Ok(body),
            Step::Expired if !restarted => {
                restarted = true;
                progress(0);
            }
            Step::Expired => return Err(Error::Offline(Provider::Google, "the upload session expired".into())),
        }
    }
}

/// One session from its opening.
fn session(transport: &mut dyn Transport, bytes: &[u8], progress: &mut dyn FnMut(u64)) -> Result<Step> {
    let total = bytes.len() as u64;
    let mut renewed = false;
    let opened = loop {
        let answer = transport.open()?;
        match answer.status {
            401 if !renewed => {
                renewed = true;
                transport.renew()?;
            }
            200..=299 => break answer,
            _ => return Err(transport.refused(answer)),
        }
    };
    let Some(session) = opened.location.filter(|location| !location.is_empty()) else {
        return Err(Error::Api(Provider::Google, opened.status, "no upload session".into()));
    };
    let mut offset = 0;
    let mut failures = 0;
    // After a failure, where Drive stands is asked before anything is sent again.
    let mut ask = false;
    loop {
        let answer = if ask {
            transport.put(&session, &status_range(total), &[])
        } else {
            let end = (offset + CHUNK).min(total);
            transport.put(&session, &content_range(offset, end, total), &bytes[offset as usize..end as usize])
        };
        let failed = match answer {
            Ok(answer) => match answer.status {
                200 | 201 => {
                    progress(total);
                    return Ok(Step::Done(answer.body));
                }
                308 => {
                    let next = next_offset(answer.range.as_deref()).min(total);
                    // Only getting further counts as getting through; a piece Drive didn't
                    // take counts as a failure.
                    let stalled = !ask && next <= offset;
                    if next > offset {
                        failures = 0;
                    }
                    offset = next;
                    ask = false;
                    progress(offset);
                    stalled
                }
                404 | 410 => return Ok(Step::Expired),
                401 if !renewed => {
                    renewed = true;
                    transport.renew()?;
                    // The piece wasn't taken: Drive is asked where it stands.
                    ask = true;
                    false
                }
                500..=599 => true,
                _ => return Err(transport.refused(answer)),
            },
            Err(Error::Offline(..)) => true,
            Err(error) => return Err(error),
        };
        if failed {
            failures += 1;
            if failures >= TRIES {
                return Err(Error::Offline(Provider::Google, "the upload kept breaking off".into()));
            }
            transport.pause(failures);
            ask = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[test]
    fn ranges_and_offsets() {
        assert_eq!(content_range(0, CHUNK, 5_000_000), "bytes 0-1048575/5000000");
        assert_eq!(content_range(4 * CHUNK, 5_000_000, 5_000_000), "bytes 4194304-4999999/5000000");
        assert_eq!(status_range(5_000_000), "bytes */5000000");
        assert_eq!(next_offset(Some("bytes=0-1048575")), 1_048_576);
        assert_eq!(next_offset(Some(" bytes=0-0 ")), 1);
        assert_eq!(next_offset(None), 0);
        assert_eq!(next_offset(Some("junk")), 0);
        assert_eq!(CHUNK % (256 * 1024), 0);
        assert!(!resumable_for(RESUMABLE_OVER) && resumable_for(RESUMABLE_OVER + 1));
        assert!(!resumable_for(64 * 1024));
    }

    /// What the fake answers next, by request.
    enum Reply {
        /// The piece is taken; Drive holds everything sent so far (308, or 200 at the end).
        Take,
        Status(u16),
        /// The connection drops.
        Drop,
    }

    #[derive(Default)]
    struct Fake {
        replies: VecDeque<Reply>,
        /// What Drive holds of the current session.
        held: u64,
        sessions: u32,
        puts: Vec<String>,
        renewals: u32,
        open_status: VecDeque<u16>,
    }

    impl Fake {
        fn with(replies: impl IntoIterator<Item = Reply>) -> Self {
            Fake { replies: replies.into_iter().collect(), ..Fake::default() }
        }

        fn holding(&self, status: u16) -> Answer {
            let range = (self.held > 0).then(|| format!("bytes=0-{}", self.held - 1));
            Answer { status, range, location: None, body: b"{\"id\":\"f\"}".to_vec() }
        }
    }

    impl Transport for Fake {
        fn open(&mut self) -> Result<Answer> {
            let status = self.open_status.pop_front().unwrap_or(200);
            if status == 200 {
                self.sessions += 1;
                self.held = 0;
            }
            Ok(Answer { status, range: None, location: Some(format!("https://upload/s{}", self.sessions)), body: Vec::new() })
        }

        fn put(&mut self, session: &str, range: &str, chunk: &[u8]) -> Result<Answer> {
            assert_eq!(session, format!("https://upload/s{}", self.sessions));
            self.puts.push(range.to_owned());
            let total: u64 = range.rsplit_once('/').unwrap().1.parse().unwrap();
            if range.starts_with("bytes */") {
                assert!(chunk.is_empty());
                return Ok(self.holding(if self.held == total { 200 } else { 308 }));
            }
            let start: u64 = range[6..].split_once('-').unwrap().0.parse().unwrap();
            assert_eq!(start, self.held, "sent from where Drive stands");
            match self.replies.pop_front().unwrap_or(Reply::Take) {
                Reply::Take => {
                    self.held += chunk.len() as u64;
                    Ok(self.holding(if self.held == total { 200 } else { 308 }))
                }
                Reply::Status(status) => Ok(Answer { status, range: None, location: None, body: Vec::new() }),
                Reply::Drop => {
                    // Half of it arrived before the line went down.
                    self.held += chunk.len() as u64 / 2;
                    Err(Error::Offline(Provider::Google, "reset".into()))
                }
            }
        }

        fn renew(&mut self) -> Result<()> {
            self.renewals += 1;
            Ok(())
        }

        fn pause(&mut self, _attempt: u32) {}

        fn refused(&self, answer: Answer) -> Error {
            Error::Api(Provider::Google, answer.status, String::new())
        }
    }

    fn run(fake: &mut Fake, len: usize) -> (Result<Vec<u8>>, Vec<u64>) {
        let bytes = vec![7u8; len];
        let mut seen = Vec::new();
        let result = upload(fake, &bytes, &mut |held| seen.push(held));
        (result, seen)
    }

    #[test]
    fn goes_up_piece_by_piece() {
        let mut fake = Fake::default();
        let (result, seen) = run(&mut fake, 2_500_000);
        assert_eq!(result.unwrap(), b"{\"id\":\"f\"}");
        assert_eq!(fake.puts, ["bytes 0-1048575/2500000", "bytes 1048576-2097151/2500000", "bytes 2097152-2499999/2500000"]);
        assert_eq!(seen, [1_048_576, 2_097_152, 2_500_000]);
        assert_eq!(fake.sessions, 1);
    }

    #[test]
    fn a_dropped_piece_goes_on_from_where_drive_stands() {
        let mut fake = Fake::with([Reply::Take, Reply::Drop, Reply::Status(503)]);
        let (result, seen) = run(&mut fake, 3 * CHUNK as usize);
        assert!(result.is_ok());
        assert_eq!(
            fake.puts,
            [
                "bytes 0-1048575/3145728",
                // Dropped after half of it arrived; asked, then sent from there.
                "bytes 1048576-2097151/3145728",
                "bytes */3145728",
                "bytes 1572864-2621439/3145728",
                // A 503: asked again.
                "bytes */3145728",
                "bytes 1572864-2621439/3145728",
                "bytes 2621440-3145727/3145728",
            ]
        );
        assert_eq!(*seen.last().unwrap(), 3 * CHUNK);
        assert_eq!(fake.sessions, 1);
    }

    #[test]
    fn gives_up_after_a_few_failures_in_a_row() {
        let mut fake = Fake::with([Reply::Status(500), Reply::Status(502), Reply::Status(503), Reply::Status(500)]);
        let (result, _) = run(&mut fake, 2 * CHUNK as usize);
        assert!(matches!(result, Err(Error::Offline(Provider::Google, _))));
    }

    #[test]
    fn an_expired_session_starts_over_once() {
        let mut fake = Fake::with([Reply::Take, Reply::Status(404)]);
        let (result, seen) = run(&mut fake, 2 * CHUNK as usize + 10);
        assert!(result.is_ok());
        assert_eq!(fake.sessions, 2);
        assert_eq!(seen, [CHUNK, 0, CHUNK, 2 * CHUNK, 2 * CHUNK + 10]);

        let mut fake = Fake::with([Reply::Status(410), Reply::Status(404)]);
        let (result, _) = run(&mut fake, 2 * CHUNK as usize);
        assert!(result.is_err());
        assert_eq!(fake.sessions, 2);
    }

    #[test]
    fn a_refused_token_is_renewed_once() {
        let mut fake = Fake::with([Reply::Take, Reply::Status(401)]);
        let (result, _) = run(&mut fake, 2 * CHUNK as usize + 1);
        assert!(result.is_ok());
        assert_eq!(fake.renewals, 1);
        assert!(fake.puts.contains(&"bytes */2097153".to_owned()));

        let mut fake = Fake::with([Reply::Status(401), Reply::Status(401)]);
        let (result, _) = run(&mut fake, 2 * CHUNK as usize);
        assert!(matches!(result, Err(Error::Api(_, 401, _))));
        assert_eq!(fake.renewals, 1);

        let mut fake = Fake { open_status: [401].into(), ..Fake::default() };
        assert!(run(&mut fake, 2 * CHUNK as usize).0.is_ok());
        assert_eq!(fake.renewals, 1);
        let mut fake = Fake { open_status: [403].into(), ..Fake::default() };
        assert!(matches!(run(&mut fake, 2 * CHUNK as usize).0, Err(Error::Api(_, 403, _))));
    }
}
