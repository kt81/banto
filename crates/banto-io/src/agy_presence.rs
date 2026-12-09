//! Whether agy has a conversation open, read from its presence file
//! (`docs/requirements/agy-data-sources-observed-2026-12-08.md`).
//!
//! agy holds `presence/<conversation id>.lock` open for as long as it has that
//! conversation, with a byte-range lock on the first byte. Reading that byte
//! from another handle fails with `ERROR_LOCK_VIOLATION` (33) while agy holds
//! it and succeeds, with zero bytes, when it does not.
//!
//! The probe takes **no lock of its own and opens without restricting anyone**:
//! it asks for full sharing (read, write, delete) and reads one byte. A probe
//! that held the file, or a lock, even for an instant could make a launching
//! agy fail to take its own lock, and agy then runs without one for the rest of
//! its life. That is why this is not a `LockFileEx` attempt, and why it is
//! `ReadFile` rather than a try-lock.
//!
//! The answer leans the way [`crate::codex_liveness`] does and for the same
//! reason (invariant 4 refuses a resume only on a positive "open"): anything the
//! probe cannot decide is [`PresenceReading::Undeterminable`], and
//! [`PresenceReading::is_open`] is false for it.

#[cfg(any(windows, test))]
use std::io;
use std::path::Path;

use crate::agy_home::AgyHome;

/// What one probe of one presence file found.
///
/// [`is_open`](Self::is_open) is false for `Undeterminable`, so a caller that
/// asks only "is it open" treats a probe that could not tell as not open. That
/// is the approved Plan 9 rule, and it leans the way `codex_liveness`'s
/// `is_live` does: a resume is refused only on a positive reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresenceReading {
    /// agy holds the conversation: the read hit its lock.
    Open,
    /// Nobody holds it: the read succeeded, or the file does not exist (agy
    /// creates it after the first prompt, and a process that left takes the lock
    /// with it).
    NotOpen,
    /// The probe could not tell: any other error, or a platform where agy's lock
    /// cannot be read this way.
    Undeterminable,
}

impl PresenceReading {
    /// Only a positive reading counts as open.
    pub fn is_open(self) -> bool {
        self == PresenceReading::Open
    }
}

/// Probe one presence file. A trait so a caller's tests can say what a file
/// reads as without a locked file on disk.
pub trait PresenceProbe {
    fn read(&self, lock_path: &Path) -> PresenceReading;
}

/// The probe against the real file. On Windows it opens with full sharing and
/// reads one byte. Elsewhere it reads nothing and answers
/// [`PresenceReading::Undeterminable`]: agy's range lock is not observable
/// through a plain read there (not measured), and a plain read would answer
/// `NotOpen` for a conversation that is open.
#[derive(Debug, Default, Clone, Copy)]
pub struct FileLockPresence;

impl PresenceProbe for FileLockPresence {
    fn read(&self, lock_path: &Path) -> PresenceReading {
        #[cfg(windows)]
        {
            presence_from_read(read_first_byte(lock_path))
        }
        #[cfg(not(windows))]
        {
            let _ = lock_path;
            PresenceReading::Undeterminable
        }
    }
}

/// Whether `conversation_id` is open, through `probe`. An id that is not one
/// path component is [`PresenceReading::Undeterminable`] without probing.
pub fn read_presence(
    home: &AgyHome,
    conversation_id: &str,
    probe: &dyn PresenceProbe,
) -> PresenceReading {
    match home.presence_lock_path(conversation_id) {
        Some(path) => probe.read(&path),
        None => PresenceReading::Undeterminable,
    }
}

/// `ERROR_LOCK_VIOLATION`: a read of a range another handle has locked.
#[cfg(any(windows, test))]
const ERROR_LOCK_VIOLATION: i32 = 33;

/// The meaning of the outcome of the one-byte read. Kept apart from the Win32
/// call so it is tested on every platform.
#[cfg(any(windows, test))]
fn presence_from_read(outcome: io::Result<usize>) -> PresenceReading {
    match outcome {
        Ok(_) => PresenceReading::NotOpen,
        Err(error) if error.raw_os_error() == Some(ERROR_LOCK_VIOLATION) => PresenceReading::Open,
        Err(error) if error.kind() == io::ErrorKind::NotFound => PresenceReading::NotOpen,
        Err(_) => PresenceReading::Undeterminable,
    }
}

/// Open `path` and read its first byte. std opens a file with all three sharing
/// flags unless told otherwise; they are named here because the whole probe
/// depends on them.
#[cfg(windows)]
fn read_first_byte(path: &Path) -> io::Result<usize> {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;

    const FILE_SHARE_READ_WRITE_DELETE: u32 = 0x1 | 0x2 | 0x4;
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ_WRITE_DELETE)
        .open(path)?;
    file.read(&mut [0u8; 1])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::path::PathBuf;

    struct Scripted {
        answer: PresenceReading,
        asked: RefCell<Vec<PathBuf>>,
    }

    impl PresenceProbe for Scripted {
        fn read(&self, lock_path: &Path) -> PresenceReading {
            self.asked.borrow_mut().push(lock_path.to_path_buf());
            self.answer
        }
    }

    #[test]
    fn the_read_outcome_decides_the_reading() {
        let os = |code| Err(io::Error::from_raw_os_error(code));
        assert_eq!(presence_from_read(os(33)), PresenceReading::Open);
        assert_eq!(presence_from_read(Ok(0)), PresenceReading::NotOpen);
        assert_eq!(presence_from_read(Ok(1)), PresenceReading::NotOpen);
        assert_eq!(
            presence_from_read(Err(io::Error::from(io::ErrorKind::NotFound))),
            PresenceReading::NotOpen
        );
        // Not a lock violation: access denied (5), a sharing violation (32).
        assert_eq!(presence_from_read(os(5)), PresenceReading::Undeterminable);
        assert_eq!(presence_from_read(os(32)), PresenceReading::Undeterminable);
        assert_eq!(
            presence_from_read(Err(io::Error::other("synthetic"))),
            PresenceReading::Undeterminable
        );
    }

    #[test]
    fn only_a_positive_reading_is_open() {
        assert!(PresenceReading::Open.is_open());
        assert!(!PresenceReading::NotOpen.is_open());
        assert!(!PresenceReading::Undeterminable.is_open());
    }

    #[test]
    fn read_presence_probes_the_conversations_lock_file() {
        let home = AgyHome::new(PathBuf::from("/synthetic/agy"));
        let probe = Scripted {
            answer: PresenceReading::Open,
            asked: RefCell::new(Vec::new()),
        };
        assert_eq!(
            read_presence(&home, "0000-synthetic", &probe),
            PresenceReading::Open
        );
        assert_eq!(
            probe.asked.into_inner(),
            vec![PathBuf::from("/synthetic/agy/presence/0000-synthetic.lock")]
        );
    }

    #[test]
    fn an_id_that_is_not_a_path_component_is_not_probed() {
        let home = AgyHome::new(PathBuf::from("/synthetic/agy"));
        let probe = Scripted {
            answer: PresenceReading::Open,
            asked: RefCell::new(Vec::new()),
        };
        assert_eq!(
            read_presence(&home, "../escape", &probe),
            PresenceReading::Undeterminable
        );
        assert!(probe.asked.borrow().is_empty());
    }

    #[cfg(not(windows))]
    #[test]
    fn off_windows_the_real_probe_does_not_decide() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.lock");
        std::fs::write(&path, b"").unwrap();
        assert_eq!(
            FileLockPresence.read(&path),
            PresenceReading::Undeterminable
        );
    }

    /// The real probe against a real range lock, taken the way agy takes its
    /// own: an exclusive `LockFileEx` on byte 0 of an empty file.
    #[cfg(windows)]
    mod windows_lock {
        use super::*;
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx,
        };
        use windows_sys::Win32::System::IO::OVERLAPPED;

        fn lock_first_byte(file: &std::fs::File) {
            // SAFETY: the handle is open for the call and the struct is plain
            // data the call reads.
            let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
            let ok = unsafe {
                LockFileEx(
                    file.as_raw_handle(),
                    LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
                    0,
                    1,
                    0,
                    &mut overlapped,
                )
            };
            assert_ne!(ok, 0, "the fixture's own lock failed");
        }

        #[test]
        fn a_held_lock_reads_open_and_a_released_one_does_not() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("synthetic.lock");
            let holder = std::fs::File::create(&path).unwrap();
            assert_eq!(FileLockPresence.read(&path), PresenceReading::NotOpen);

            lock_first_byte(&holder);
            assert_eq!(FileLockPresence.read(&path), PresenceReading::Open);
            // Asking again changes nothing.
            assert_eq!(FileLockPresence.read(&path), PresenceReading::Open);

            drop(holder);
            assert_eq!(FileLockPresence.read(&path), PresenceReading::NotOpen);
        }

        #[test]
        fn the_probe_leaves_nothing_held_behind() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("synthetic.lock");
            let file = std::fs::File::create(&path).unwrap();
            assert_eq!(FileLockPresence.read(&path), PresenceReading::NotOpen);
            // A lock taken after the probe succeeds at once, as agy's would.
            lock_first_byte(&file);
        }

        #[test]
        fn a_missing_file_is_not_open() {
            let dir = tempfile::tempdir().unwrap();
            assert_eq!(
                FileLockPresence.read(&dir.path().join("absent.lock")),
                PresenceReading::NotOpen
            );
        }
    }
}
