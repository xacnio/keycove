// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: GPL-3.0-or-later

//! Attachment transfer progress of a round. The app polls [`SyncProgress::view`]; nothing calls
//! back. Only blobs count; snapshot, look and label are small and not shown.

use keycove_core::vault::files::size_text;
use keycove_i18n::tr;
use std::sync::{Mutex, MutexGuard};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Idle,
    Uploading,
    Downloading,
}

/// Cheap to poll; shared between the round's thread and the app's.
#[derive(Debug, Default)]
pub struct SyncProgress {
    now: Mutex<Now>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Now {
    direction: Direction,
    files_done: u32,
    files_total: u32,
    /// Bytes of finished files.
    finished: u64,
    /// Bytes moved of the current file.
    current: u64,
    bytes_total: u64,
}

impl SyncProgress {
    pub fn new() -> Self {
        Self::default()
    }

    /// `None` while no attachment moves.
    pub fn view(&self) -> Option<ProgressView> {
        let now = *self.lock();
        if now.direction == Direction::Idle || now.files_total == 0 {
            return None;
        }
        Some(ProgressView {
            direction: now.direction,
            files_done: now.files_done.min(now.files_total),
            files_total: now.files_total,
            bytes_done: (now.finished + now.current).min(now.bytes_total),
            bytes_total: now.bytes_total,
        })
    }

    pub(crate) fn start(&self, direction: Direction, files: usize, bytes: u64) {
        *self.lock() = Now {
            direction,
            files_total: u32::try_from(files).unwrap_or(u32::MAX),
            bytes_total: bytes,
            ..Now::default()
        };
    }

    pub(crate) fn file_bytes(&self, bytes: u64) {
        self.lock().current = bytes;
    }

    /// Counts the current file as `size` bytes, done or skipped.
    pub(crate) fn file_done(&self, size: u64) {
        let mut now = self.lock();
        now.files_done = now.files_done.saturating_add(1);
        now.finished = now.finished.saturating_add(size);
        now.current = 0;
    }

    pub(crate) fn reset(&self) {
        *self.lock() = Now::default();
    }

    fn lock(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Resets to idle on drop, so a round that errors leaves nothing showing.
pub(crate) struct IdleOnDrop<'a>(pub(crate) &'a SyncProgress);

impl Drop for IdleOnDrop<'_> {
    fn drop(&mut self) {
        self.0.reset();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProgressView {
    /// Never idle.
    pub direction: Direction,
    pub files_done: u32,
    pub files_total: u32,
    /// Sealed sizes.
    pub bytes_done: u64,
    pub bytes_total: u64,
}

impl ProgressView {
    pub fn uploading(&self) -> bool {
        self.direction == Direction::Uploading
    }

    /// 0 to 1, by bytes, or by files when sizes are unknown.
    pub fn fraction(&self) -> f32 {
        let fraction = if self.bytes_total > 0 {
            self.bytes_done as f64 / self.bytes_total as f64
        } else if self.files_total > 0 {
            f64::from(self.files_done) / f64::from(self.files_total)
        } else {
            0.
        };
        fraction.clamp(0., 1.) as f32
    }

    /// Rounded down: 100 only once everything moved.
    fn percent(&self) -> u32 {
        (self.fraction() * 100.).floor() as u32
    }

    /// Status line: "Uploading attachments… 42%".
    pub fn text(&self) -> String {
        let percent = self.percent();
        if self.uploading() {
            tr!("Uploading attachments… {percent}%", percent)
        } else {
            tr!("Downloading attachments… {percent}%", percent)
        }
    }

    /// Tooltip or settings: "Uploading attachment 2 of 5 · 3,1 MB of 8,4 MB".
    pub fn detail(&self) -> String {
        let current = (self.files_done + 1).min(self.files_total);
        let count = self.files_total;
        let (done, size) = (size_text(self.bytes_done), size_text(self.bytes_total));
        if self.uploading() {
            tr!("Uploading attachment {current} of {count} · {done} of {size}", current, count, done, size)
        } else {
            tr!("Downloading attachment {current} of {count} · {done} of {size}", current, count, done, size)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_files_and_bytes_and_goes_idle() {
        let progress = SyncProgress::new();
        assert_eq!(progress.view(), None);
        progress.start(Direction::Uploading, 0, 0);
        assert_eq!(progress.view(), None);

        progress.start(Direction::Uploading, 2, 3 * 1024 * 1024);
        let view = progress.view().unwrap();
        assert_eq!((view.files_done, view.files_total, view.bytes_done), (0, 2, 0));
        assert_eq!(view.text(), "Uploading attachments… 0%");
        assert_eq!(view.detail(), "Uploading attachment 1 of 2 · 0 B of 3,0 MB");

        progress.file_bytes(1024 * 1024);
        assert_eq!(progress.view().unwrap().text(), "Uploading attachments… 33%");
        progress.file_done(2 * 1024 * 1024);
        progress.file_bytes(512 * 1024);
        let view = progress.view().unwrap();
        assert_eq!((view.files_done, view.bytes_done), (1, 2 * 1024 * 1024 + 512 * 1024));
        assert_eq!(view.detail(), "Uploading attachment 2 of 2 · 2,5 MB of 3,0 MB");
        // A size past the total still caps at 100%.
        progress.file_bytes(5 * 1024 * 1024);
        assert_eq!(progress.view().unwrap().fraction(), 1.);
        progress.file_done(1024 * 1024);
        let view = progress.view().unwrap();
        assert_eq!(view.text(), "Uploading attachments… 100%");
        assert_eq!(view.detail(), "Uploading attachment 2 of 2 · 3,0 MB of 3,0 MB");

        {
            let _idle = IdleOnDrop(&progress);
            progress.start(Direction::Downloading, 1, 0);
            let view = progress.view().unwrap();
            assert!(!view.uploading());
            // Sizes unknown: by files.
            assert_eq!(view.fraction(), 0.);
            assert_eq!(view.text(), "Downloading attachments… 0%");
        }
        assert_eq!(progress.view(), None);
    }
}
