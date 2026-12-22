//! One project's memories: `<id>.md` files in a directory, read under a shared
//! lock and changed under an exclusive one, so that between banto processes a
//! revision checked is still the revision written over. A person's editor takes
//! no lock: the revision catches an edit saved before banto reads the file
//! under its lock, and not one saved between that read and the write.
//!
//! An id finds its file by the names the directory lists, never by opening
//! `<id>.md`: on a case-insensitive volume that opens a file of another id.
//!
//! No symbolic link is followed into or out of the store: a memory file that is
//! one counts as broken, and a project directory or lock that is one is refused.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use banto_core::memory::MemoryError;
use banto_core::memory::id::validate_id;
use banto_core::memory::note::{Memory, parse_memory};
use banto_core::memory::tools::{
    self, ForgetRequest, ListRequest, ListResponse, Loaded, ReadRequest, ReadResponse, SaveRequest,
    SaveResponse, SearchRequest, SearchResponse,
};

use super::files::{Access, LOCK_WAIT, lock, lock_if_present, retry, write_file_atomic};
use super::{StoreError, io_error, new_id, now_ms};
use crate::data_dir::DataDir;

const EXTENSION: &str = ".md";

/// What the directory holds under a memory's name: the names less their
/// extension, as the directory spells them.
#[derive(Default)]
struct Listed {
    files: Vec<String>,
    /// Links, and whatever else is neither a file nor a directory: there, and
    /// not to be opened.
    links: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ProjectMemory {
    dir: PathBuf,
    lock_path: PathBuf,
}

impl ProjectMemory {
    /// Touches nothing; the directory is made by the first operation.
    pub fn open(data_dir: &DataDir, project_id: &str) -> Result<Self, StoreError> {
        let paths = data_dir
            .project_memory_dir(project_id)
            .zip(data_dir.project_memory_lock_path(project_id));
        let (dir, lock_path) = paths.ok_or_else(|| MemoryError::InvalidId {
            id: project_id.to_string(),
        })?;
        Ok(Self { dir, lock_path })
    }

    /// The directory holding this project's memory files.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The file memory `id` is kept in, whether or not one is there.
    pub fn path_of(&self, id: &str) -> PathBuf {
        self.file(id)
    }

    pub fn list(&self, request: &ListRequest) -> Result<ListResponse, StoreError> {
        let (memories, skipped) = self.load_all()?;
        Ok(tools::list(&memories, skipped, request)?)
    }

    pub fn search(&self, request: &SearchRequest) -> Result<SearchResponse, StoreError> {
        let (memories, skipped) = self.load_all()?;
        Ok(tools::search(&memories, skipped, request)?)
    }

    pub fn read(&self, request: &ReadRequest) -> Result<ReadResponse, StoreError> {
        let ids = request.ids()?;
        let _lock = self.lock(Access::Shared)?;
        let listed = self.listed()?;
        let found = ids
            .into_iter()
            .map(|id| {
                let loaded = match self.bytes_of(&listed, id) {
                    Ok(None) => Loaded::Missing,
                    Ok(Some(bytes)) => {
                        parse_memory(id, &bytes).map_or(Loaded::Corrupt, Loaded::Found)
                    }
                    Err(_) => Loaded::Corrupt,
                };
                (id.to_string(), loaded)
            })
            .collect();
        Ok(tools::read(found))
    }

    pub fn save(&self, request: SaveRequest) -> Result<SaveResponse, StoreError> {
        let input = request.validate()?;
        let _lock = self.lock(Access::Exclusive)?;
        let listed = self.listed()?;
        let planned = match &input.update {
            Some((id, _)) => {
                let existing = self.bytes_of(&listed, id)?;
                input.plan(existing.as_deref(), id, now_ms())?
            }
            None => {
                let (id, now_ms) = loop {
                    let (id, now_ms) = new_id()?;
                    let mut taken = listed.files.iter().chain(&listed.links);
                    if !taken.any(|stem| stem.eq_ignore_ascii_case(&id)) {
                        break (id, now_ms);
                    }
                };
                input.plan(None, &id, now_ms)?
            }
        };
        let path = self.file(&planned.answer.id);
        write_file_atomic(&path, planned.file_text.as_bytes()).map_err(io_error(path))?;
        Ok(planned.answer)
    }

    pub fn forget(&self, request: &ForgetRequest) -> Result<(), StoreError> {
        validate_id(&request.id)?;
        let _lock = self.lock(Access::Exclusive)?;
        let existing = self.bytes_of(&self.listed()?, &request.id)?;
        request.check(existing.as_deref())?;
        let path = self.file(&request.id);
        retry(|| fs::remove_file(&path)).map_err(io_error(&path))
    }

    fn lock(&self, access: Access) -> Result<File, StoreError> {
        // Before making anything: both calls would write through a link.
        refuse_link(&self.dir)?;
        fs::create_dir_all(&self.dir).map_err(io_error(&self.dir))?;
        refuse_link(&self.lock_path)?;
        lock(&self.lock_path, access, LOCK_WAIT)
    }

    fn file(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}{EXTENSION}"))
    }

    fn listed(&self) -> Result<Listed, StoreError> {
        let mut listed = Listed::default();
        for entry in fs::read_dir(&self.dir).map_err(io_error(&self.dir))? {
            let entry = entry.map_err(io_error(&self.dir))?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Some(stem) = name.strip_suffix(EXTENSION) else {
                continue;
            };
            if name.starts_with(".tmp-") {
                continue;
            }
            // Of the entry itself: a link is not followed.
            match entry.file_type() {
                Ok(kind) if kind.is_file() => listed.files.push(stem.to_string()),
                Ok(kind) if kind.is_dir() => {}
                _ => listed.links.push(stem.to_string()),
            }
        }
        Ok(listed)
    }

    /// The file of the memory `id`, if one listed is exactly that.
    fn bytes_of(&self, listed: &Listed, id: &str) -> Result<Option<Vec<u8>>, StoreError> {
        if listed.links.iter().any(|stem| stem == id) {
            return Err(MemoryError::CorruptExisting { id: id.to_string() }.into());
        }
        if !listed.files.iter().any(|stem| stem == id) {
            return Ok(None);
        }
        let path = self.file(id);
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(io_error(path)(error)),
        }
    }

    /// Every memory, and how many files are not one. One bad file does not cost
    /// the rest.
    fn load_all(&self) -> Result<(Vec<Memory>, usize), StoreError> {
        let _lock = self.lock(Access::Shared)?;
        Ok(self.load_listed(self.listed()?))
    }

    /// [`Self::load_all`] for a reader that must create nothing: no directory,
    /// no lock file. `None` when the project has no directory yet, which is a
    /// project with no memories and not a failure. The lock is taken only if its
    /// file is there (see [`lock_if_present`]); a link where the directory or the
    /// lock file belongs is refused, as it is for every other operation.
    pub fn load_all_without_writing(&self) -> Result<Option<(Vec<Memory>, usize)>, StoreError> {
        refuse_link(&self.dir)?;
        match fs::metadata(&self.dir) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(io_error(&self.dir)(error)),
        }
        refuse_link(&self.lock_path)?;
        let _lock = lock_if_present(&self.lock_path, Access::Shared, LOCK_WAIT)?;
        Ok(Some(self.load_listed(self.listed()?)))
    }

    fn load_listed(&self, listed: Listed) -> (Vec<Memory>, usize) {
        let mut memories = Vec::new();
        let mut skipped = listed.links.len();
        for stem in listed.files {
            match fs::read(self.file(&stem)) {
                Ok(bytes) => match parse_memory(&stem, &bytes) {
                    Ok(memory) => memories.push(memory),
                    Err(_) => skipped += 1,
                },
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(_) => skipped += 1,
            }
        }
        (memories, skipped)
    }
}

/// Refuses `path` if it is a symbolic link; a path with nothing at it passes.
fn refuse_link(path: &Path) -> Result<(), StoreError> {
    match fs::symlink_metadata(path) {
        Ok(found) if found.is_symlink() => Err(io_error(path)(io::Error::new(
            io::ErrorKind::InvalidInput,
            "is a symbolic link, which banto does not write through",
        ))),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error(path)(error)),
    }
}
