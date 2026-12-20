//! The shell's half of noticing that agy's index changed when the file watch does
//! not say so. On macOS FSEvents reports a write to a file its writer holds open
//! only when the writer closes it, and agy holds its `-wal` open for the whole run:
//! a conversation's row, committed to the `-wal` within a second or two of the
//! first prompt, reached the list about 30 s later, when the first turn ended
//! (`docs/requirements/agy-data-sources-observed-macos-2026-12-10.md`, "Watching
//! the directory"). notify's FSEvents backend already runs at no latency and with
//! no deferral, and watching the `-wal` by its own path is no different, so nothing
//! in the watch's settings shortens it.
//!
//! So the files are looked at, not waited for. On the one-second tick the caller
//! takes an [`IndexStamp`](banto_io::agy_index::IndexStamp) (size and modification
//! time of the index and its `-wal`, by `stat`; a commit changed it within 10 to
//! 40 ms in a measurement) and [`StampWatch::poll`] says whether it differs from the
//! last one, which is a reason for one ordinary reload. Nothing is written, and the
//! `-shm`, the only file banto's own read touches, is not stamped, so a read does
//! not ask for the next.
//!
//! A reload the file watch asks for in the same moment stamps too, so the two do not
//! each reload for one commit. A reload that came from elsewhere (an archive, say)
//! does not stamp: the next tick reloads once more, and then agrees.

/// macOS delivers open WAL writes late. Linux delivers WAL `MODIFY`, but the
/// agy home is not watched if absent at startup (or registration fails), so
/// later commits can be missed. Windows measurements are in
/// `docs/requirements/agy-data-sources-observed-2026-12-08.md`.
pub(super) const WATCHES_INDEX_STAT: bool = cfg!(any(target_os = "macos", target_os = "linux"));

/// The last stamp seen. Generic so the decision is tested without files.
#[derive(Debug)]
pub(super) struct StampWatch<T> {
    seen: Option<T>,
}

impl<T> Default for StampWatch<T> {
    fn default() -> Self {
        Self { seen: None }
    }
}

impl<T: PartialEq> StampWatch<T> {
    /// Whether `now` differs from the last stamp, remembering `now`. The first stamp
    /// has nothing to differ from: the list was loaded when banto started, so it is
    /// the baseline and asks for nothing.
    pub(super) fn poll(&mut self, now: T) -> bool {
        let changed = self.seen.as_ref().is_some_and(|seen| *seen != now);
        self.seen = Some(now);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_stamp_is_a_baseline_and_asks_for_nothing() {
        let mut watch = StampWatch::default();
        assert!(!watch.poll(1));
    }

    #[test]
    fn a_stamp_that_changed_asks_for_one_reload() {
        let mut watch = StampWatch::default();
        assert!(!watch.poll(1));
        assert!(watch.poll(2));
        assert!(!watch.poll(2), "the same stamp again asks for nothing");
    }

    #[test]
    fn a_stamp_that_stays_the_same_asks_for_nothing_however_often() {
        let mut watch = StampWatch::default();
        for _ in 0..5 {
            assert!(!watch.poll(7));
        }
    }

    #[test]
    fn a_stamp_taken_for_a_reload_that_was_happening_anyway_absorbs_the_change() {
        // The caller stamps when the file watch asks for a reload too, and ORs the
        // answers: that reload read the commit, so the next tick finds nothing new.
        let mut watch = StampWatch::default();
        assert!(!watch.poll(1));
        let _ = watch.poll(2);
        assert!(!watch.poll(2));
    }

    #[test]
    fn files_that_appear_or_vanish_are_changes_and_files_that_stay_absent_are_not() {
        // `None` is a file that is not there, as the real stamp holds it.
        let mut watch = StampWatch::default();
        assert!(!watch.poll(None));
        assert!(!watch.poll(None));
        assert!(watch.poll(Some(1)));
        assert!(watch.poll(None), "a file that was removed is a change");
        assert!(!watch.poll(None));
    }

    #[test]
    fn the_index_is_stamped_on_macos_and_linux() {
        assert_eq!(
            WATCHES_INDEX_STAT,
            cfg!(any(target_os = "macos", target_os = "linux"))
        );
    }
}
