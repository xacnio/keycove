// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! JSON in and out of protected memory. Serialising measures first and writes into an exact-size
//! [`SecretBytes`], so no growing `Vec` leaves plaintext in freed heap. Known gap: serde_json's
//! unwiped scratch buffer for strings with escapes.

use keycove_i18n::t;
use crate::{Error, Result};
use keycove_crypto::SecretBytes;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io::{self, Write};
use zeroize::Zeroizing;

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

/// Text that wipes what it leaves behind when it grows; a plain `String` leaves copies in the heap.
#[derive(Default)]
pub(crate) struct SecretText(Zeroizing<String>);

impl SecretText {
    pub(crate) fn push_str(&mut self, text: &str) {
        let wanted = self.0.len() + text.len();
        if wanted > self.0.capacity() {
            let mut larger = Zeroizing::new(String::with_capacity(wanted.max(self.0.capacity() * 2).max(64)));
            larger.push_str(&self.0);
            self.0 = larger;
        }
        self.0.push_str(text);
    }

    pub(crate) fn push(&mut self, character: char) {
        self.push_str(character.encode_utf8(&mut [0; 4]));
    }

    pub(crate) fn into_inner(self) -> Zeroizing<String> {
        self.0
    }
}

impl std::ops::Deref for SecretText {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

/// `chars` in one buffer of the right size.
pub(crate) fn secret_chars(chars: impl Iterator<Item = char> + Clone) -> Zeroizing<Vec<char>> {
    let mut out = Zeroizing::new(Vec::with_capacity(chars.clone().count()));
    out.extend(chars);
    out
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
