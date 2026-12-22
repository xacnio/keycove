// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! A window that opens by itself takes no answer in its first moments: a click or key meant for
//! what was under it must not count.

use std::time::{Duration, Instant};

const SETTLE: Duration = Duration::from_millis(500);

/// Since when the question now on screen has been there.
#[derive(Default)]
pub struct Settled {
    shown: Option<(u64, Instant)>,
}

impl Settled {
    /// Call while drawing. Another `question` starts over.
    pub fn drawn(&mut self, question: u64) {
        if self.shown.is_none_or(|(shown, _)| shown != question) {
            self.shown = Some((question, Instant::now()));
        }
    }

    pub fn ready(&self) -> bool {
        self.shown.is_some_and(|(_, since)| since.elapsed() >= SETTLE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_question_waits_again() {
        let mut settled = Settled::default();
        assert!(!settled.ready());
        settled.drawn(1);
        assert!(!settled.ready());
        settled.shown = Some((1, Instant::now() - SETTLE));
        settled.drawn(1);
        assert!(settled.ready());
        settled.drawn(2);
        assert!(!settled.ready());
    }
}
