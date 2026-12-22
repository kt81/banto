//! What `banto memory sync` keeps under `memories/sync/`, apart from the store:
//! the clones of what it syncs with, one lock for the whole of a sync, and for
//! each project the record of what this machine and the repository last held
//! alike. The record's format is `banto_core::memory::sync::base`'s; here it is
//! only bytes.

use std::fs::{self, File};
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use banto_core::memory::MemoryError;

use super::files::{Access, LOCK_WAIT, lock, write_file_atomic};
use super::store::refuse_link;
use super::{StoreError, io_error};
use crate::data_dir::DataDir;

/// The right to sync, held until dropped: one sync at a time per data
/// directory, whatever the project, since a clone is shared by all that sync
/// with one URL. It is not the lock a session's `memory_save` waits for.
#[derive(Debug)]
pub struct SyncState {
    data_dir: DataDir,
    _lock: File,
}

impl SyncState {
    pub fn lock(data_dir: &DataDir) -> Result<Self, StoreError> {
        Self::lock_within(data_dir, LOCK_WAIT)
    }

    fn lock_within(data_dir: &DataDir, wait: Duration) -> Result<Self, StoreError> {
        let dir = data_dir.memory_sync_dir();
        // Before making anything: both calls would write through a link.
        refuse_link(&dir)?;
        fs::create_dir_all(&dir).map_err(io_error(&dir))?;
        let lock_path = data_dir.memory_sync_lock_path();
        refuse_link(&lock_path)?;
        Ok(Self {
            data_dir: data_dir.clone(),
            _lock: lock(&lock_path, Access::Exclusive, wait)?,
        })
    }

    /// Where the clone of `url` is kept, whether or not one is there yet.
    pub fn repository_path(&self, url: &str) -> Result<PathBuf, StoreError> {
        let path = self.data_dir.memory_sync_repository_path(url);
        refuse_link(&path)?;
        Ok(path)
    }

    /// The base record of a project, `None` if none was ever written.
    pub fn read_base(&self, project_id: &str) -> Result<Option<Vec<u8>>, StoreError> {
        let path = self.base_path(project_id)?;
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(io_error(path)(error)),
        }
    }

    /// Replaces the base record of a project, whole or not at all.
    pub fn write_base(&self, project_id: &str, record: &[u8]) -> Result<(), StoreError> {
        let path = self.base_path(project_id)?;
        write_file_atomic(&path, record).map_err(io_error(path))
    }

    fn base_path(&self, project_id: &str) -> Result<PathBuf, StoreError> {
        let path = self
            .data_dir
            .memory_sync_base_path(project_id)
            .ok_or_else(|| MemoryError::InvalidId {
                id: project_id.to_string(),
            })?;
        if let Some(dir) = path.parent() {
            refuse_link(dir)?;
        }
        refuse_link(&path)?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const SHORT: Duration = Duration::from_millis(30);

    fn world() -> (tempfile::TempDir, DataDir) {
        let temp = tempfile::tempdir().unwrap();
        let data_dir = DataDir::new(temp.path().join("data"));
        (temp, data_dir)
    }

    #[test]
    fn one_sync_at_a_time() {
        let (_temp, data_dir) = world();
        let first = SyncState::lock_within(&data_dir, SHORT).unwrap();
        let second = SyncState::lock_within(&data_dir, SHORT);
        assert!(matches!(second, Err(StoreError::LockTimeout(_))));
        drop(first);
        SyncState::lock_within(&data_dir, SHORT).unwrap();
    }

    #[test]
    fn a_base_record_is_read_back_byte_for_byte_and_is_each_projects_own() {
        let (_temp, data_dir) = world();
        let state = SyncState::lock(&data_dir).unwrap();
        assert_eq!(state.read_base("p1").unwrap(), None);
        let record = "\u{feff}a = \"日本語\"\r\n".as_bytes();
        state.write_base("p1", record).unwrap();
        assert_eq!(state.read_base("p1").unwrap().as_deref(), Some(record));
        assert_eq!(state.read_base("p2").unwrap(), None);
        state.write_base("p1", b"next").unwrap();
        assert_eq!(state.read_base("p1").unwrap().unwrap(), b"next");
        let kept: Vec<_> = fs::read_dir(data_dir.memory_sync_dir().join("base"))
            .unwrap()
            .collect();
        assert_eq!(kept.len(), 1, "no temporary file is left: {kept:?}");
        assert!(state.read_base("../p1").is_err());
        assert!(state.write_base("../p1", b"x").is_err());
    }

    #[cfg(unix)]
    fn symlink(target: &Path, link: &Path) -> io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }

    #[cfg(windows)]
    fn symlink(target: &Path, link: &Path) -> io::Result<()> {
        if target.is_dir() {
            std::os::windows::fs::symlink_dir(target, link)
        } else {
            std::os::windows::fs::symlink_file(target, link)
        }
    }

    /// Windows needs Developer Mode or elevation for a symbolic link, which a
    /// machine running the tests may not have.
    fn linked(target: &Path, link: &Path) -> bool {
        symlink(target, link)
            .inspect_err(|error| eprintln!("SKIPPED (cannot create the link here: {error})"))
            .is_ok()
    }

    #[test]
    fn a_link_in_place_of_a_base_record_is_refused_both_ways() {
        let (temp, data_dir) = world();
        let state = SyncState::lock(&data_dir).unwrap();
        let outside = temp.path().join("outside");
        fs::write(&outside, b"theirs").unwrap();
        state.write_base("p1", b"mine").unwrap();
        let path = data_dir.memory_sync_base_path("p1").unwrap();
        fs::remove_file(&path).unwrap();
        if !linked(&outside, &path) {
            return;
        }
        assert!(state.read_base("p1").is_err());
        assert!(state.write_base("p1", b"new").is_err());
        assert!(fs::symlink_metadata(&path).unwrap().is_symlink());
        assert_eq!(fs::read(&outside).unwrap(), b"theirs");
    }

    #[test]
    fn a_link_in_place_of_a_directory_or_the_lock_is_refused() {
        let (temp, data_dir) = world();
        let elsewhere = temp.path().join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::create_dir_all(data_dir.memories_dir()).unwrap();
        let sync = data_dir.memory_sync_dir();
        if !linked(&elsewhere, &sync) {
            return;
        }
        assert!(SyncState::lock(&data_dir).is_err());
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);

        // A symbolic link to a directory is removed differently per platform.
        fs::remove_file(&sync)
            .or_else(|_| fs::remove_dir(&sync))
            .unwrap();
        fs::create_dir_all(&sync).unwrap();
        let target = temp.path().join("their-lock");
        fs::write(&target, b"").unwrap();
        if !linked(&target, &data_dir.memory_sync_lock_path()) {
            return;
        }
        assert!(SyncState::lock(&data_dir).is_err());
        fs::remove_file(data_dir.memory_sync_lock_path()).unwrap();

        let state = SyncState::lock(&data_dir).unwrap();
        if !linked(&elsewhere, &sync.join("base")) {
            return;
        }
        assert!(state.read_base("p1").is_err());
        assert!(state.write_base("p1", b"x").is_err());
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
        let repository = data_dir.memory_sync_repository_path("url");
        if !linked(&elsewhere, &repository) {
            return;
        }
        assert!(state.repository_path("url").is_err());
    }

    #[test]
    fn each_url_has_its_own_clone() {
        let (_temp, data_dir) = world();
        let state = SyncState::lock(&data_dir).unwrap();
        let one = state.repository_path("git@host:a/b.git").unwrap();
        assert_eq!(state.repository_path("git@host:a/b.git").unwrap(), one);
        assert_ne!(state.repository_path("git@host:a/c.git").unwrap(), one);
    }
}
