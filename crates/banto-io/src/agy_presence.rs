//! Whether agy has a conversation open, read from its presence file
//! (`docs/requirements/agy-data-sources-observed-2026-12-08.md` for Windows,
//! `docs/requirements/agy-data-sources-observed-macos-2026-12-10.md` for macOS).
//!
//! An agy holds `presence/<conversation id>.lock` open, with a lock, while it has
//! that conversation open. Only the first one does: a second agy on the same
//! conversation took none (macOS, agy 1.5.30, once), so a free lock says that no agy
//! holds it, not that none has the conversation open (AGENTS.md invariant 4's named
//! limit). On Windows the lock is a byte-range lock on the first
//! byte: reading that byte from another handle fails with
//! `ERROR_LOCK_VIOLATION` (33) while agy holds it and succeeds, with zero bytes,
//! when it does not. On macOS it is a lock on the whole file that
//! `fcntl(F_GETLK)` reports with a pid of -1, which is how `flock(2)` and
//! open-file-description locks look and a POSIX `fcntl` lock does not (measured
//! on agy 1.5.28, Darwin 27.2.0). Which of the two it is cannot be told from
//! outside, and the probe does not need to know.
//!
//! The probe takes **no lock of its own and opens without restricting anyone**.
//! On Windows it asks for full sharing (read, write, delete) and reads one byte;
//! on macOS it opens the file read-only and asks `F_GETLK` whether a write lock
//! over the whole file would be blocked. A probe that held the file, or a lock,
//! even for an instant could make a launching agy fail to take its own lock, and
//! agy then runs without one for the rest of its life. That is why neither is a
//! try-lock (`LockFileEx`, `flock(LOCK_NB)`, `F_SETLK`): on Windows a reader that
//! took a shared lock made agy warn and take none; on macOS only `F_GETLK` was run
//! across launches, so a try-lock there is untested and kept out.
//!
//! The answer leans the way [`crate::codex_liveness`] does and for the same
//! reason (invariant 4 refuses a resume only on a positive "open"): anything the
//! probe cannot decide is [`PresenceReading::Undeterminable`], and
//! [`PresenceReading::is_open`] is false for it.

#[cfg(any(windows, target_os = "macos", test))]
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
    /// No agy holds its lock: the read succeeded, or the file does not exist (agy
    /// creates it after the first prompt, and a process that left takes the lock
    /// with it). Not "no agy has it open": see the module doc.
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
/// reads one byte; on macOS it asks `fcntl(F_GETLK)` about the whole file.
/// Elsewhere it reads nothing and answers [`PresenceReading::Undeterminable`]:
/// agy's lock is not measured there, and a plain read would answer `NotOpen` for
/// a conversation that is open. It is not `cfg(unix)`: on Linux `F_GETLK` does
/// not report an `flock(2)` lock (not measured), so the same code would answer
/// `NotOpen` for an open conversation, which is worse than not answering.
#[derive(Debug, Default, Clone, Copy)]
pub struct FileLockPresence;

impl PresenceProbe for FileLockPresence {
    fn read(&self, lock_path: &Path) -> PresenceReading {
        #[cfg(windows)]
        {
            presence_from_read(read_first_byte(lock_path))
        }
        #[cfg(target_os = "macos")]
        {
            presence_from_blocked(write_lock_is_blocked(lock_path))
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = lock_path;
            PresenceReading::Undeterminable
        }
    }
}

/// Whether [`FileLockPresence`] can tell an open conversation from a closed one
/// on this platform: Windows and macOS, where agy's lock was measured. The list
/// shows agy only where this holds (`startup::agy_home_in`), because on another
/// platform every row would read by age alone and one running would look stopped.
/// A test pins it to what the real probe answers, so a platform added to the
/// probe cannot stay unlisted, nor the reverse.
pub const READABLE_HERE: bool = cfg!(any(windows, target_os = "macos"));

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

/// The meaning of the answer to "would a write lock over the whole file be
/// blocked". Kept apart from the `fcntl` call, and from the numbers `l_type` takes
/// (they differ between operating systems), so it is tested on every platform.
#[cfg(any(target_os = "macos", test))]
fn presence_from_blocked(outcome: io::Result<bool>) -> PresenceReading {
    match outcome {
        Ok(true) => PresenceReading::Open,
        Ok(false) => PresenceReading::NotOpen,
        Err(error) if error.kind() == io::ErrorKind::NotFound => PresenceReading::NotOpen,
        Err(_) => PresenceReading::Undeterminable,
    }
}

/// Open `path` read-only and ask `fcntl(F_GETLK)` whether an exclusive lock over
/// the whole file (`l_start` 0, `l_len` 0) would be blocked by a lock somebody
/// holds. Takes no lock. `true` for any holder, which is all the caller needs:
/// the pid of a `flock(2)` or open-file-description holder is -1, so who holds it
/// is not asked.
///
/// The whole file and a write lock, because that is the only question that sees
/// every kind: asked for a read lock, a shared holder is not in the way, and
/// asked for byte 0 alone, it is not the question a whole-file holder blocks.
/// agy's lock answered the same to byte 0, 1, 5 and the whole file.
///
/// Closing the descriptor here would drop a POSIX lock this process held on the
/// same file; banto takes none on a presence file.
#[cfg(target_os = "macos")]
fn write_lock_is_blocked(path: &Path) -> io::Result<bool> {
    use std::os::fd::AsRawFd;

    let file = std::fs::File::open(path)?;
    let mut query = libc::flock {
        l_start: 0,
        l_len: 0,
        l_pid: 0,
        l_type: libc::F_WRLCK,
        l_whence: libc::SEEK_SET as libc::c_short,
    };
    // SAFETY: the descriptor is open for the call, and `query` is the plain
    // struct `F_GETLK` reads and fills in; nothing is retained.
    let status = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETLK, &mut query) };
    if status == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(query.l_type != libc::F_UNLCK)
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
    fn a_blocked_write_lock_decides_the_reading() {
        assert_eq!(presence_from_blocked(Ok(true)), PresenceReading::Open);
        assert_eq!(presence_from_blocked(Ok(false)), PresenceReading::NotOpen);
        assert_eq!(
            presence_from_blocked(Err(io::Error::from(io::ErrorKind::NotFound))),
            PresenceReading::NotOpen
        );
        // Anything else the call said is not an answer: a permission error, a
        // failed `fcntl`.
        assert_eq!(
            presence_from_blocked(Err(io::Error::from(io::ErrorKind::PermissionDenied))),
            PresenceReading::Undeterminable
        );
        assert_eq!(
            presence_from_blocked(Err(io::Error::from_raw_os_error(22))),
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

    #[test]
    fn the_platform_gate_is_whether_the_real_probe_gives_an_answer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("unlocked.lock");
        std::fs::write(&path, b"").unwrap();
        // A file nobody holds: where the lock is read this is `NotOpen`, and
        // where it is not read, `Undeterminable`.
        assert_eq!(
            FileLockPresence.read(&path) != PresenceReading::Undeterminable,
            READABLE_HERE
        );
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn where_agys_lock_is_not_measured_the_real_probe_does_not_decide() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.lock");
        std::fs::write(&path, b"").unwrap();
        assert_eq!(
            FileLockPresence.read(&path),
            PresenceReading::Undeterminable
        );
    }

    /// The real probe against a real lock, taken in this process with
    /// `flock(2)`, which is what agy's lock reports as (a whole-file write lock
    /// with a pid of -1).
    ///
    /// The fixture is `flock`, and `fcntl(F_SETLK)` would be wrong: a POSIX lock is
    /// per process, so `F_GETLK` never reports this process's own lock back to it,
    /// and a fixture built that way reads `NotOpen` whatever it holds. `flock` is
    /// per open file description, so a second descriptor in this process sees it.
    /// std's `File::lock` is not used: it promises "a lock", not `flock(2)`.
    #[cfg(target_os = "macos")]
    mod macos_lock {
        use super::*;
        use std::os::fd::AsRawFd;

        fn flock(file: &std::fs::File, operation: libc::c_int) -> bool {
            // SAFETY: the descriptor is open for the call.
            unsafe { libc::flock(file.as_raw_fd(), operation) == 0 }
        }

        #[test]
        fn a_held_lock_reads_open_and_a_released_one_does_not() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("synthetic.lock");
            let holder = std::fs::File::create(&path).unwrap();
            assert_eq!(FileLockPresence.read(&path), PresenceReading::NotOpen);

            assert!(flock(&holder, libc::LOCK_EX | libc::LOCK_NB));
            assert_eq!(FileLockPresence.read(&path), PresenceReading::Open);
            // Asking again changes nothing: the probe holds nothing it would have
            // to give back.
            assert_eq!(FileLockPresence.read(&path), PresenceReading::Open);

            assert!(flock(&holder, libc::LOCK_UN));
            assert_eq!(FileLockPresence.read(&path), PresenceReading::NotOpen);
        }

        #[test]
        fn a_lock_whose_holder_closed_reads_not_open() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("synthetic.lock");
            let holder = std::fs::File::create(&path).unwrap();
            assert!(flock(&holder, libc::LOCK_EX | libc::LOCK_NB));
            assert_eq!(FileLockPresence.read(&path), PresenceReading::Open);

            drop(holder);
            assert_eq!(FileLockPresence.read(&path), PresenceReading::NotOpen);
        }

        #[test]
        fn a_shared_lock_reads_open_too() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("synthetic.lock");
            let holder = std::fs::File::create(&path).unwrap();
            assert!(flock(&holder, libc::LOCK_SH | libc::LOCK_NB));
            // A read-lock question would call this free; the write-lock one does not.
            assert_eq!(FileLockPresence.read(&path), PresenceReading::Open);
        }

        #[test]
        fn the_probe_leaves_nothing_held_behind() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("synthetic.lock");
            let file = std::fs::File::create(&path).unwrap();
            assert_eq!(FileLockPresence.read(&path), PresenceReading::NotOpen);
            // A lock taken, on a new descriptor, after the probe succeeds at once,
            // as agy's would.
            let later = std::fs::File::open(&path).unwrap();
            assert!(flock(&later, libc::LOCK_EX | libc::LOCK_NB));
            drop(file);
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
