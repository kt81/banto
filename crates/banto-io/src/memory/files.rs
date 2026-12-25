//! Locks and writes. A lock file is empty, is never deleted, and is opened for
//! reading and writing, for the reasons [`crate::instance_lock`] records.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use super::{StoreError, io_error};

/// How long to wait for another banto process to finish: what banto gives
/// SQLite as its `busy_timeout`.
pub(super) const LOCK_WAIT: Duration = Duration::from_secs(5);

const LONGEST_PAUSE: Duration = Duration::from_millis(50);
const RETRIES: u32 = 7;
/// Names tried for a temporary file before giving up: with 64 random bits in
/// one, a second collision already means something else is wrong.
const TEMP_NAMES: u32 = 8;

#[derive(Debug, Clone, Copy)]
pub(super) enum Access {
    Shared,
    Exclusive,
}

/// The lock on `path`, held until the file is dropped. The directory must exist.
pub(super) fn lock(path: &Path, access: Access, wait: Duration) -> Result<File, StoreError> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(io_error(path))?;
    wait_for(file, path, access, wait)
}

/// [`lock`] on a lock file that is already there, and `None` if it is not, for a
/// reader that must leave nothing behind. Where no lock file was ever made, no
/// writer has been here, and the first one's file is renamed into place whole, so
/// reading without the lock sees it complete or not at all. The file is opened for
/// writing, as [`lock`] opens it, so a place banto may not write in fails here as
/// it would there.
pub(super) fn lock_if_present(
    path: &Path,
    access: Access,
    wait: Duration,
) -> Result<Option<File>, StoreError> {
    let file = match OpenOptions::new().read(true).write(true).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io_error(path)(error)),
    };
    wait_for(file, path, access, wait).map(Some)
}

fn wait_for(file: File, path: &Path, access: Access, wait: Duration) -> Result<File, StoreError> {
    let started = Instant::now();
    let mut pause = Duration::from_millis(1);
    loop {
        let taken = match access {
            Access::Shared => file.try_lock_shared(),
            Access::Exclusive => file.try_lock(),
        };
        match taken {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if started.elapsed() < wait => {
                thread::sleep(pause);
                pause = (pause * 2).min(LONGEST_PAUSE);
            }
            Err(TryLockError::WouldBlock) => {
                return Err(StoreError::LockTimeout(path.to_path_buf()));
            }
            Err(TryLockError::Error(source)) => return Err(io_error(path)(source)),
        }
    }
}

/// Runs `operation` again for a while if it fails: on Windows a scanner such as
/// Defender can hold a just-written file for a moment, and a rename or a removal
/// is refused meanwhile. A lasting failure costs under a second.
pub(super) fn retry(mut operation: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let mut pause = Duration::from_millis(5);
    for _ in 0..RETRIES {
        if operation().is_ok() {
            return Ok(());
        }
        thread::sleep(pause);
        pause *= 2;
    }
    operation()
}

/// Replaces `path` with `bytes` so that a reader sees the old file or the new
/// one, never part of one: written to a `.tmp-*` file beside it, flushed to disk
/// and renamed over. The directory is created if it is not there.
pub fn write_file_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_through(path, bytes, None, temporary_name)
}

/// [`write_file_atomic`] that gives the new file `permissions`, those of the one
/// it replaces: the rename brings the temporary file's own, which are whatever
/// the umask says, so a file kept private would not stay so. Set before the
/// first byte is written. A symlink at `path` is replaced by a file, not
/// followed.
pub(crate) fn write_file_atomic_with(
    path: &Path,
    bytes: &[u8],
    permissions: Option<fs::Permissions>,
) -> io::Result<()> {
    write_through(path, bytes, permissions, temporary_name)
}

fn temporary_name() -> io::Result<String> {
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(format!(".tmp-{:016x}", u64::from_le_bytes(random)))
}

/// [`write_file_atomic`] with the temporary file's name chosen by the caller.
fn write_through(
    path: &Path,
    bytes: &[u8],
    permissions: Option<fs::Permissions>,
    name: impl FnMut() -> io::Result<String>,
) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no directory to write in"))?;
    fs::create_dir_all(dir)?;
    let (temporary, mut file) = create_temporary(dir, name)?;
    let written = permissions
        .map_or(Ok(()), |permissions| file.set_permissions(permissions))
        .and_then(|()| file.write_all(bytes))
        .and_then(|()| file.sync_all());
    drop(file);
    let written = written.and_then(|()| retry(|| fs::rename(&temporary, path)));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// A file that was not there before. Only such a file may be removed again: a
/// name already taken is another writer's.
fn create_temporary(
    dir: &Path,
    mut name: impl FnMut() -> io::Result<String>,
) -> io::Result<(PathBuf, File)> {
    let mut tried = 0;
    loop {
        let temporary = dir.join(name()?);
        tried += 1;
        match File::create_new(&temporary) {
            Ok(file) => return Ok((temporary, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && tried < TEMP_NAMES => {}
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: Duration = Duration::from_millis(30);

    fn timed_out(result: Result<File, StoreError>) -> bool {
        matches!(result, Err(StoreError::LockTimeout(_)))
    }

    #[test]
    fn readers_share_a_lock_and_a_writer_excludes_everyone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".lock");
        let first = lock(&path, Access::Shared, SHORT).unwrap();
        let second = lock(&path, Access::Shared, SHORT).unwrap();
        assert!(timed_out(lock(&path, Access::Exclusive, SHORT)));
        drop((first, second));
        let writer = lock(&path, Access::Exclusive, SHORT).unwrap();
        assert!(timed_out(lock(&path, Access::Shared, SHORT)));
        assert!(timed_out(lock(&path, Access::Exclusive, SHORT)));
        drop(writer);
        assert!(path.exists(), "the lock file is never deleted");
    }

    #[test]
    fn a_lock_that_is_not_there_is_not_made_and_one_that_is_there_is_taken() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".lock");
        assert!(
            lock_if_present(&path, Access::Shared, SHORT)
                .unwrap()
                .is_none()
        );
        assert!(!path.exists(), "looking for the lock must not make it");
        let missing_dir = dir.path().join("absent").join(".lock");
        assert!(
            lock_if_present(&missing_dir, Access::Shared, SHORT)
                .unwrap()
                .is_none()
        );
        assert!(!dir.path().join("absent").exists());

        drop(lock(&path, Access::Exclusive, SHORT).unwrap());
        let held = lock_if_present(&path, Access::Exclusive, SHORT)
            .unwrap()
            .unwrap();
        assert!(timed_out(lock(&path, Access::Shared, SHORT)));
        let blocked = lock_if_present(&path, Access::Shared, SHORT);
        assert!(matches!(blocked, Err(StoreError::LockTimeout(_))));
        drop(held);
    }

    #[test]
    fn a_waiting_writer_gets_the_lock_once_it_is_free() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".lock");
        let held = lock(&path, Access::Exclusive, SHORT).unwrap();
        thread::scope(|scope| {
            let waiter = scope.spawn(|| lock(&path, Access::Exclusive, LOCK_WAIT).map(drop));
            thread::sleep(SHORT);
            drop(held);
            waiter.join().unwrap().unwrap();
        });
    }

    #[test]
    fn a_retried_operation_stops_at_its_first_success_and_gives_up_in_the_end() {
        let mut calls = 0;
        retry(|| {
            calls += 1;
            if calls < 3 {
                Err(io::Error::other("busy"))
            } else {
                Ok(())
            }
        })
        .unwrap();
        assert_eq!(calls, 3);
        let mut calls = 0;
        assert!(
            retry(|| {
                calls += 1;
                Err(io::Error::other("busy"))
            })
            .is_err()
        );
        assert_eq!(calls, RETRIES + 1);
    }

    #[test]
    fn a_taken_temporary_name_is_left_alone_and_another_is_tried() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        let taken = dir.path().join(".tmp-taken");
        fs::write(&taken, b"theirs").unwrap();
        let mut names = [".tmp-taken", ".tmp-free"].into_iter();
        write_through(&path, b"mine", None, || {
            Ok(names.next().unwrap().to_string())
        })
        .unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"mine");
        assert_eq!(fs::read(&taken).unwrap(), b"theirs");

        let mut calls = 0;
        let gave_up = write_through(&path, b"new", None, || {
            calls += 1;
            Ok(".tmp-taken".to_string())
        });
        assert_eq!(gave_up.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(calls, TEMP_NAMES);
        assert_eq!(fs::read(&taken).unwrap(), b"theirs");
        assert_eq!(fs::read(&path).unwrap(), b"mine");
    }

    #[test]
    fn an_atomic_write_replaces_the_file_and_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("made").join("a.json");
        write_file_atomic(&path, b"one").unwrap();
        write_file_atomic(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        // A target that cannot be replaced: the temporary file is taken away.
        let taken = dir.path().join("made").join("taken");
        fs::create_dir_all(taken.join("inside")).unwrap();
        assert!(write_file_atomic(&taken, b"x").is_err());
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 2);
    }
}
