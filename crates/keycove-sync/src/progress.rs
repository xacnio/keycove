//! How far a round got moving attachments (blobs), for the apps to show while it runs.
//!
//! The app owns one [`SyncProgress`] (as an `Arc`), hands it to [`crate::engine::round`] and
//! [`crate::engine::Prepared::send`], and polls [`SyncProgress::view`] from its UI thread while a
//! round runs: nothing calls back into the app. Only attachment blobs count; the snapshot, the
//! look and the label are small and go by unseen. The words are the same on every platform
//! ([`ProgressView::text`], [`ProgressView::detail`]).

use keycove_core::vault::files::size_text;
use keycove_i18n::tr;
use std::sync::{Mutex, MutexGuard};

/// Which way attachments are moving.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Idle,
    Uploading,
    Downloading,
}

/// Where the attachments of the running round are. Cheap to poll; shared between the round's
/// thread and the app's.
#[derive(Debug, Default)]
pub struct SyncProgress {
    now: Mutex<Now>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Now {
    direction: Direction,
    files_done: u32,
    files_total: u32,
    /// The bytes of the files done.
    finished: u64,
    /// The bytes moved of the file under way.
    current: u64,
    bytes_total: u64,
}

impl SyncProgress {
    pub fn new() -> Self {
        Self::default()
    }

    /// Where it stands, or `None` while no attachment moves.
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

    /// `files` attachments of `bytes` in all start moving `direction`.
    pub(crate) fn start(&self, direction: Direction, files: usize, bytes: u64) {
        *self.lock() = Now {
            direction,
            files_total: u32::try_from(files).unwrap_or(u32::MAX),
            bytes_total: bytes,
            ..Now::default()
        };
    }

    /// `bytes` of the file under way have moved so far.
    pub(crate) fn file_bytes(&self, bytes: u64) {
        self.lock().current = bytes;
    }

    /// The file under way is done (or passed over): it counts as `size` bytes.
    pub(crate) fn file_done(&self, size: u64) {
        let mut now = self.lock();
        now.files_done = now.files_done.saturating_add(1);
        now.finished = now.finished.saturating_add(size);
        now.current = 0;
    }

    /// Nothing moves any more.
    pub(crate) fn reset(&self) {
        *self.lock() = Now::default();
    }

    fn lock(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Sets the progress back to idle when dropped: a round that ends, also by an error, leaves
/// nothing showing.
pub(crate) struct IdleOnDrop<'a>(pub(crate) &'a SyncProgress);

impl Drop for IdleOnDrop<'_> {
    fn drop(&mut self) {
        self.0.reset();
    }
}

/// The attachments under way at one moment ([`SyncProgress::view`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProgressView {
    /// [`Direction::Uploading`] or [`Direction::Downloading`], never idle.
    pub direction: Direction,
    /// Attachments done so far, of `files_total`.
    pub files_done: u32,
    pub files_total: u32,
    /// Bytes moved so far, of `bytes_total` (sealed sizes).
    pub bytes_done: u64,
    pub bytes_total: u64,
}

impl ProgressView {
    pub fn uploading(&self) -> bool {
        self.direction == Direction::Uploading
    }

    /// How much is done, 0 to 1, for a progress bar: by bytes, or by files when the sizes aren't
    /// known.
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

    /// Whole percent, rounded down: 100 only once everything moved.
    fn percent(&self) -> u32 {
        (self.fraction() * 100.).floor() as u32
    }

    /// Short, for a status line or the title bar: "Uploading attachments… 42%".
    pub fn text(&self) -> String {
        let percent = self.percent();
        if self.uploading() {
            tr!("Uploading attachments… {percent}%", percent)
        } else {
            tr!("Downloading attachments… {percent}%", percent)
        }
    }

    /// Longer, for a tooltip or the sync settings: "Uploading attachment 2 of 5 · 3,1 MB of 8,4 MB".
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
        // Nothing to move: nothing to show.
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
        // A size that grew past the total doesn't go past 100%.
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
