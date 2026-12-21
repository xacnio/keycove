// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Shared by `build.rs` and the crate: the keystream and shuffle that hide the embedded client
//! values. Both come from one per-build random seed, so the binary holds no pad and no byte order.
//! Obfuscation only; it keeps the values out of `strings` and simple byte scans.

/// SplitMix64.
pub(crate) struct Stream(u64);

impl Stream {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub(crate) fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

/// The seed is stored in two parts that only mean something together.
pub(crate) fn seed(parts: [u64; 2]) -> u64 {
    parts[0] ^ parts[1].rotate_left(23)
}

/// Where each byte of the plain blob sits in the stored one (Fisher–Yates).
pub(crate) fn order(seed: u64, len: usize) -> Vec<usize> {
    let mut stream = Stream::new(seed ^ 0x5bd1_e995_c2b2_ae35);
    let mut order: Vec<usize> = (0..len).collect();
    for index in (1..len).rev() {
        let other = (stream.next() % (index as u64 + 1)) as usize;
        order.swap(index, other);
    }
    order
}
