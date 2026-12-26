//! Appends a line of [`banto_core::wake_log`] to `logs/wake.log`.
//!
//! Unlike `panes.log` this file has several writing processes — the UI and every
//! `_wake` waiter — so there is no handle held open, and the rotation is done
//! under a lock file: two writers that both saw it over size would otherwise
//! rename twice, the second moving a near-empty file over the old generation.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const FILE_NAME: &str = "wake.log";
pub const MAX_BYTES: u64 = 4 * 1024 * 1024;

pub fn wall_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

/// Failures are swallowed: the record never changes what its writer does.
pub fn append(logs_dir: &Path, line: &str) {
    append_within(logs_dir, line, MAX_BYTES);
}

fn append_within(logs_dir: &Path, line: &str, max_bytes: u64) {
    if fs::create_dir_all(logs_dir).is_err() {
        return;
    }
    let path = logs_dir.join(FILE_NAME);
    rotate(&path, max_bytes);
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = file.write_all(format!("{line}\n").as_bytes());
    }
}

/// Skipped, never waited for, when another writer holds the lock.
fn rotate(path: &Path, max_bytes: u64) {
    let over = || fs::metadata(path).is_ok_and(|m| m.len() >= max_bytes);
    if !over() {
        return;
    }
    let Ok(lock) = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("log.lock"))
    else {
        return;
    };
    if lock.try_lock().is_ok() && over() {
        let _ = fs::rename(path, path.with_extension("log.1"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_log_moves_to_the_one_older_file() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        for line in ["first", "second", "third"] {
            append_within(&logs, line, 6);
        }
        let read = |name| fs::read_to_string(logs.join(name)).unwrap();
        assert_eq!(read("wake.log"), "third\n");
        assert_eq!(read("wake.log.1"), "second\n");
    }

    #[test]
    fn a_writer_that_does_not_get_the_lock_appends_without_rotating() {
        let dir = tempfile::tempdir().unwrap();
        append_within(dir.path(), "first", 1);
        let lock = fs::File::create(dir.path().join("wake.log.lock")).unwrap();
        lock.try_lock().unwrap();
        append_within(dir.path(), "second", 1);
        assert_eq!(
            fs::read_to_string(dir.path().join("wake.log")).unwrap(),
            "first\nsecond\n"
        );
    }
}
