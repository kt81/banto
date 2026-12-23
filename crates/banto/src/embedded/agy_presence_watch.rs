//! The shell's half of noticing that the list's reading of an agy conversation's
//! presence lock is out of date. The list reads a lock only when it is loaded, and
//! loads when something changed; on macOS a lock can change with nothing else
//! changing (`docs/requirements/agy-data-sources-observed-macos-2026-12-10.md`,
//! "Watching the directory" and "What banto does with it"):
//!
//! - closing: `kill -9`, and a clean `/exit` after about 90 s of idle, wrote neither
//!   the index nor its `-wal`, so a row would read alive until some other reload;
//! - opening: when `-wal` and `-shm` were left behind (by a kill, or after that idle
//!   exit), an agy that starts on a conversation wrote neither the index nor the
//!   `-wal` (only a crash log and the `-shm`, and the watch ignores both). The row
//!   then read stopped for as long as nothing else caused a reload, 15 s and more.
//!   Without leftovers the `-wal` created at launch reloaded the list, and that
//!   reload came about 0.2 s after agy took its lock: a margin, not a rule.
//!
//! So the lock is what is watched, not the files. On the one-second tick, read again
//! the presence of each agy row the list shows and ask for one ordinary reload when
//! a reading differs from what the list last read for it, in either direction. The
//! decision is [`AgyPresenceWatch::poll`], with no I/O of its own: the caller says
//! what the list read and how to read a lock now. A row is asked about once while it
//! stays different, so an index that cannot be read (the reload would keep the old
//! rows) does not repeat the reload every second.
//!
//! On macOS the cost is one `F_GETLK` per listed row a second, about 17 µs each
//! (measured). On Linux a batch takes one snapshot of `/proc/locks` per tick, made
//! of a few reads of it.

use std::collections::BTreeSet;

use banto_io::agy_home::AgyHome;
use banto_io::agy_presence::PresenceProbe;

/// macOS can open or close without an index change. On Linux the agy watch
/// excludes presence files, and notify's open and close-write events are filtered
/// as access; a lock acquisition itself emits no event (Linux, agy 1.6.1).
pub(super) const WATCHES_PRESENCE: bool = cfg!(any(target_os = "macos", target_os = "linux"));

/// Which rows a reload has already been asked for while they differ.
#[derive(Debug, Default)]
pub(super) struct AgyPresenceWatch {
    asked: BTreeSet<String>,
}

impl AgyPresenceWatch {
    /// Read the listed paths as a batch only on a tick. Invalid ids remain
    /// undeterminable and therefore are not open.
    pub(super) fn poll_reading(
        &mut self,
        tick_due: bool,
        rows: &[(String, bool)],
        home: &AgyHome,
        probe: &dyn PresenceProbe,
    ) -> bool {
        if !tick_due || rows.is_empty() {
            return self.poll(tick_due, rows, |_| false);
        }
        let paths: Vec<_> = rows
            .iter()
            .filter_map(|(id, _)| home.presence_lock_path(id).map(|path| (id, path)))
            .collect();
        let open: BTreeSet<&str> = if paths.is_empty() {
            BTreeSet::new()
        } else {
            let readings = probe.read_many(
                &paths
                    .iter()
                    .map(|(_, path)| path.clone())
                    .collect::<Vec<_>>(),
            );
            paths
                .iter()
                .zip(readings)
                .filter_map(|((id, _), reading)| reading.is_open().then_some(id.as_str()))
                .collect()
        };
        self.poll(true, rows, |id| open.contains(id))
    }

    /// Whether a reload is wanted now. `rows` is the agy rows the list shows, each
    /// with whether the list last read it as alive; `open` reads one id's presence
    /// and says whether it is open. Nothing is read between ticks or with no rows.
    pub(super) fn poll(
        &mut self,
        tick_due: bool,
        rows: &[(String, bool)],
        open: impl Fn(&str) -> bool,
    ) -> bool {
        if !tick_due {
            return false;
        }
        let differing: BTreeSet<String> = rows
            .iter()
            .filter(|(id, alive)| open(id) != *alive)
            .map(|(id, _)| id.clone())
            .collect();
        // A row that agrees again, or that the list no longer shows, is forgotten,
        // so its next difference is a new one.
        self.asked.retain(|id| differing.contains(id));
        let wanted = differing.iter().any(|id| !self.asked.contains(id));
        self.asked.extend(differing);
        wanted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Rows as the list read them: the ids that were alive, then the ids that were not.
    fn rows(alive: &[&str], not_alive: &[&str]) -> Vec<(String, bool)> {
        alive
            .iter()
            .map(|id| (id.to_string(), true))
            .chain(not_alive.iter().map(|id| (id.to_string(), false)))
            .collect()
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
        assert!(watch.poll(true, &rows(&["a", "b"], &[]), |id| reads.read(id)));
    }

    #[test]
    fn a_row_the_list_shows_as_not_alive_that_opened_asks_for_one_reload() {
        let mut watch = AgyPresenceWatch::default();
        let reads = Reads::new(&["b"]);
        assert!(watch.poll(true, &rows(&["a"], &["b"]), |id| reads.read(id)));
        // The list has not been read again, and the lock still says the same.
        assert!(!watch.poll(true, &rows(&["a"], &["b"]), |id| reads.read(id)));
    }

    #[test]
    fn rows_the_lock_agrees_with_ask_for_nothing_however_often() {
        let mut watch = AgyPresenceWatch::default();
        let reads = Reads::new(&["a", "b"]);
        for _ in 0..3 {
            assert!(!watch.poll(true, &rows(&["a", "b"], &["c"]), |id| reads.read(id)));
        }
        assert_eq!(reads.asked.borrow().len(), 9, "every listed row is read");
    }

    #[test]
    fn nothing_is_read_between_ticks_or_with_no_rows() {
        let mut watch = AgyPresenceWatch::default();
        let reads = Reads::new(&["a"]);
        assert!(!watch.poll(false, &rows(&["b"], &["a"]), |id| reads.read(id)));
        assert!(!watch.poll(true, &[], |id| reads.read(id)));
        assert!(reads.asked.borrow().is_empty());
    }

    #[test]
    fn a_row_that_stays_different_is_asked_about_once() {
        // The reload that follows may fail to read the index and keep the row as
        // it was; asking again every second would repeat that failure.
        let mut watch = AgyPresenceWatch::default();
        let reads = Reads::new(&[]);
        assert!(watch.poll(true, &rows(&["a"], &[]), |id| reads.read(id)));
        assert!(!watch.poll(true, &rows(&["a"], &[]), |id| reads.read(id)));
        assert!(!watch.poll(true, &rows(&["a"], &[]), |id| reads.read(id)));
    }

    #[test]
    fn a_reload_that_brings_the_list_to_the_lock_is_not_asked_for_again() {
        let mut watch = AgyPresenceWatch::default();
        let reads = Reads::new(&["b"]);
        assert!(watch.poll(true, &rows(&[], &["b"]), |id| reads.read(id)));
        // The reload read the lock too, and the list now says alive.
        assert!(!watch.poll(true, &rows(&["b"], &[]), |id| reads.read(id)));
        assert!(!watch.poll(true, &rows(&["b"], &[]), |id| reads.read(id)));
    }

    #[test]
    fn a_second_row_differing_asks_again() {
        let mut watch = AgyPresenceWatch::default();
        assert!(watch.poll(true, &rows(&["a", "b"], &[]), |id| id == "b"));
        // `a` is still closed and already asked about; `b` closes now.
        assert!(watch.poll(true, &rows(&["a", "b"], &[]), |_| false));
        assert!(!watch.poll(true, &rows(&["a", "b"], &[]), |_| false));
    }

    #[test]
    fn a_row_that_agreed_again_and_differs_again_is_a_new_difference() {
        let mut watch = AgyPresenceWatch::default();
        assert!(watch.poll(true, &rows(&["a"], &[]), |_| false));
        assert!(!watch.poll(true, &rows(&["a"], &[]), |_| true));
        assert!(watch.poll(true, &rows(&["a"], &[]), |_| false));
    }

    #[test]
    fn a_row_the_list_stopped_showing_is_forgotten() {
        let mut watch = AgyPresenceWatch::default();
        assert!(watch.poll(true, &rows(&["a"], &[]), |_| false));
        // The reload dropped the row, so it is no longer read at all.
        assert!(!watch.poll(true, &[], |_| false));
        assert!(watch.poll(true, &rows(&["a"], &[]), |_| false));
    }

    #[test]
    fn a_tick_reads_all_valid_paths_in_one_batch() {
        use banto_io::agy_presence::PresenceReading;
        use std::cell::Cell;
        use std::path::{Path, PathBuf};
        struct Batch(Cell<usize>);
        impl PresenceProbe for Batch {
            fn read(&self, _: &Path) -> PresenceReading {
                panic!("expected a batch")
            }
            fn read_many(&self, paths: &[PathBuf]) -> Vec<PresenceReading> {
                self.0.set(self.0.get() + 1);
                assert_eq!(paths.len(), 2);
                paths
                    .iter()
                    .map(|path| {
                        if path.file_stem().unwrap() == "open" {
                            PresenceReading::Open
                        } else {
                            PresenceReading::NotOpen
                        }
                    })
                    .collect()
            }
        }
        let probe = Batch(Cell::new(0));
        let home = AgyHome::new(PathBuf::from("/synthetic/agy"));
        let mut watch = AgyPresenceWatch::default();
        let rows = rows(&["closed"], &["open", "../bad"]);
        assert!(!watch.poll_reading(false, &rows, &home, &probe));
        assert_eq!(probe.0.get(), 0);
        assert!(watch.poll_reading(true, &rows, &home, &probe));
        assert_eq!(probe.0.get(), 1);
        assert!(!watch.poll_reading(true, &rows, &home, &probe));
        assert_eq!(probe.0.get(), 2);
        assert!(!watch.poll_reading(true, &[], &home, &probe));
        assert_eq!(probe.0.get(), 2);
    }

    #[test]
    fn the_presence_watch_is_built_for_macos_and_linux() {
        assert_eq!(
            WATCHES_PRESENCE,
            cfg!(any(target_os = "macos", target_os = "linux"))
        );
    }
}
