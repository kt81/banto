//! The shared memory on disk: the I/O half of `banto_core::memory`, which holds
//! the rules. Everything here is under banto's data directory; the directory
//! whose project is asked about is only read.
//!
//! - [`project`] which project a directory is, and its id in `projects.toml`
//! - [`store`] one project's memory files and the five operations on them, and a
//!   read that makes nothing
//! - [`files`] the lock, the retried rename and the atomic write they share

use std::io;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use banto_core::memory::MemoryError;
use banto_core::memory::id::generate_id;
use banto_core::memory::project::{PathRules, ProjectIndexError};

mod files;
mod project;
mod store;

pub use files::write_file_atomic;
pub use project::{
    ProjectLocation, ProjectLookup, ProjectResolution, locate_project, lookup_project,
    lookup_project_with_home, resolve_or_register_project, resolve_or_register_project_with_home,
};
pub use store::ProjectMemory;

/// How this platform reads a path. The one place the platform is asked: the
/// rules themselves are `banto_core`'s and are tested for all of them.
pub fn path_rules() -> PathRules {
    PathRules {
        fold_case: cfg!(any(windows, target_os = "macos")),
        windows_prefixes: cfg!(windows),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// A refusal the calling agent is told and can act on.
    #[error(transparent)]
    Memory(#[from] MemoryError),
    /// `projects.toml` cannot be read. It is left as it is.
    #[error(transparent)]
    Index(#[from] ProjectIndexError),
    #[error("timed out waiting for the lock {}", .0.display())]
    LockTimeout(PathBuf),
    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },
    /// A project root is kept as text, and a lossy spelling could name two
    /// directories at once.
    #[error("{} is not valid UTF-8", .0.display())]
    NonUtf8Path(PathBuf),
    #[error("no entropy for a new id: {0}")]
    Entropy(String),
}

fn io_error(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> StoreError {
    let path = path.into();
    move |source| StoreError::Io { path, source }
}

/// The wall clock in Unix milliseconds.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0))
}

/// A fresh id and the time it carries.
fn new_id() -> Result<(String, u64), StoreError> {
    let now_ms = now_ms();
    let mut entropy = [0u8; 10];
    getrandom::fill(&mut entropy).map_err(|error| StoreError::Entropy(error.to_string()))?;
    Ok((generate_id(now_ms, entropy), now_ms))
}
