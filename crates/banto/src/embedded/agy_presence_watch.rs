//! The shell's half of noticing that an agy conversation the list shows as alive
//! has closed. The list reads a presence lock only when it is loaded, and loads
//! when something changed; for agy on macOS nothing changes when a conversation
//! closes in two cases that were measured (`docs/requirements/agy-data-sources-
//! observed-macos-2026-12-10.md`, "Watching the directory"):
//!
//! - `kill -9`: neither the index nor its `-wal` is written (three runs);
//! - a clean `/exit` after about 90 s of idle: the index and the `-wal` were not
//!   written either (two runs; the `-wal` kept the modification time of about a
//!   second after launch, the main file kept its hash).
//!
//! So the row would read alive until some other reload. On Windows an exit always
//! wrote the index, which is why nothing like this exists there, and Windows was
//! not measured for a kill, so it is not built there (`WATCHES_PRESENCE`).
//!
//! What this does: on the one-second tick, read again the presence of each agy row
//! the list last read as alive, and ask for one ordinary reload when one of them
//! does not read as open any more. The decision is [`AgyPresenceWatch::poll`], with
//! no I/O of its own: the caller says which ids were alive and how to read one. A
//! row is asked about once while it stays closed, so an index that cannot be read
//! (the reload would keep the old rows, alive ones included) does not repeat the
//! reload every second. The reading costs about 17 µs a row (`F_GETLK`, measured),
//! and only the alive rows are read, which is usually none to a few.

use std::collections::BTreeSet;

/// Whether this build watches presence. macOS only: the lock is read there, and a
/// close with no write to the index was measured there.
pub(super) const WATCHES_PRESENCE: bool = cfg!(target_os = "macos");

/// Which closed rows a reload has already been asked for.
#[derive(Debug, Default)]
pub(super) struct AgyPresenceWatch {
    asked: BTreeSet<String>,
}

impl AgyPresenceWatch {
    /// Whether a reload is wanted now. `alive` is the ids the list last read as
    /// alive; `open` reads one id's presence and says whether it is open. Nothing
    /// is read between ticks or when no row is alive.
    pub(super) fn poll(
        &mut self,
        tick_due: bool,
        alive: &[String],
        open: impl Fn(&str) -> bool,
    ) -> bool {
        if !tick_due {
            return false;
        }
        let closed: BTreeSet<String> = alive.iter().filter(|id| !open(id)).cloned().collect();
        // A row that reads open again, or that the list no longer shows as alive,
        // is forgotten, so its next close is a new one.
        self.asked.retain(|id| closed.contains(id));
        let wanted = closed.iter().any(|id| !self.asked.contains(id));
        self.asked.extend(closed);
        wanted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    /// A reader that says which ids are open, and writes down which it was asked.
    struct Reads {
        open: Vec<&'static str>,
        asked: RefCell<Vec<String>>,
    }

    impl Reads {
        fn new(open: &[&'static str]) -> Self {
            Self {
                open: open.to_vec(),
                asked: RefCell::new(Vec::new()),
            }
        }

        fn read(&self, id: &str) -> bool {
            self.asked.borrow_mut().push(id.to_string());
            self.open.contains(&id)
        }
    }

    #[test]
    fn a_row_that_closed_asks_for_one_reload() {
        let mut watch = AgyPresenceWatch::default();
        let reads = Reads::new(&["a"]);
        assert!(watch.poll(true, &ids(&["a", "b"]), |id| reads.read(id)));
    }

    #[test]
    fn rows_that_are_all_still_open_ask_for_nothing_however_often() {
        let mut watch = AgyPresenceWatch::default();
        let reads = Reads::new(&["a", "b"]);
        for _ in 0..3 {
            assert!(!watch.poll(true, &ids(&["a", "b"]), |id| reads.read(id)));
        }
        assert_eq!(reads.asked.borrow().len(), 6);
    }

    #[test]
    fn nothing_is_read_between_ticks_or_when_no_row_is_alive() {
        let mut watch = AgyPresenceWatch::default();
        let reads = Reads::new(&[]);
        assert!(!watch.poll(false, &ids(&["a"]), |id| reads.read(id)));
        assert!(!watch.poll(true, &[], |id| reads.read(id)));
        assert!(reads.asked.borrow().is_empty());
    }

    #[test]
    fn a_row_that_stays_closed_is_asked_about_once() {
        // The reload that follows may fail to read the index and keep the row as
        // it was; asking again every second would repeat that failure.
        let mut watch = AgyPresenceWatch::default();
        let reads = Reads::new(&[]);
        assert!(watch.poll(true, &ids(&["a"]), |id| reads.read(id)));
        assert!(!watch.poll(true, &ids(&["a"]), |id| reads.read(id)));
        assert!(!watch.poll(true, &ids(&["a"]), |id| reads.read(id)));
    }

    #[test]
    fn a_second_row_closing_asks_again() {
        let mut watch = AgyPresenceWatch::default();
        assert!(watch.poll(true, &ids(&["a", "b"]), |id| id == "b"));
        // `a` is still closed and already asked about; `b` closes now.
        assert!(watch.poll(true, &ids(&["a", "b"]), |_| false));
        assert!(!watch.poll(true, &ids(&["a", "b"]), |_| false));
    }

    #[test]
    fn a_row_that_opened_again_and_closes_again_is_a_new_close() {
        let mut watch = AgyPresenceWatch::default();
        assert!(watch.poll(true, &ids(&["a"]), |_| false));
        assert!(!watch.poll(true, &ids(&["a"]), |_| true));
        assert!(watch.poll(true, &ids(&["a"]), |_| false));
    }

    #[test]
    fn a_row_the_list_stopped_showing_as_alive_is_forgotten() {
        let mut watch = AgyPresenceWatch::default();
        assert!(watch.poll(true, &ids(&["a"]), |_| false));
        // The reload made it an aged row, so it is no longer read at all.
        assert!(!watch.poll(true, &[], |_| false));
        assert!(watch.poll(true, &ids(&["a"]), |_| false));
    }

    #[test]
    fn the_presence_watch_is_built_for_macos_only() {
        assert_eq!(WATCHES_PRESENCE, cfg!(target_os = "macos"));
    }
}
