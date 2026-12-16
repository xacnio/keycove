//! JSON in and out of protected memory.
//!
//! Serialising first measures the output, then writes it into a [`SecretBytes`] of exactly that
//! size, so no growing `Vec` leaves partial plaintext copies behind in freed heap. Parsing reads
//! from the protected buffer; [`crate::SecretString`] fields copy straight into protected memory.
//! (serde_json briefly uses an unwiped scratch buffer for strings that contain escapes, such as
//! a password with a `"` or `\`; that residue is a known, accepted gap.)

use keycove_i18n::t;
use crate::{Error, Result};
use keycove_crypto::SecretBytes;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io::{self, Write};

pub fn to_secret_json<T: Serialize>(value: &T) -> Result<SecretBytes> {
    let mut counter = Counter(0);
    serde_json::to_writer(&mut counter, value).map_err(|_| Error::Corrupt(t("couldn’t serialize item")))?;
    let mut out = SecretBytes::zeroed(counter.0);
    let mut writer = SliceWriter {
        buffer: out.expose_mut(),
        at: 0,
    };
    serde_json::to_writer(&mut writer, value).map_err(|_| Error::Corrupt(t("couldn’t serialize item")))?;
    debug_assert_eq!(writer.at, out.len());
    Ok(out)
}

pub fn from_secret_json<T: DeserializeOwned>(bytes: &SecretBytes) -> Result<T> {
    serde_json::from_slice(bytes.expose()).map_err(|_| Error::Corrupt(t("unreadable item")))
}

struct Counter(usize);

impl Write for Counter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0 += data.len();
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct SliceWriter<'a> {
    buffer: &'a mut [u8],
    at: usize,
}

impl Write for SliceWriter<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let end = self.at + data.len();
        let target = self
            .buffer
            .get_mut(self.at..end)
            .ok_or_else(|| io::Error::other("output grew between passes"))?;
        target.copy_from_slice(data);
        self.at = end;
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
