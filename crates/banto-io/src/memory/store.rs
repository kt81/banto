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
use banto_core::memory::id::{compute_revision, validate_id};
use banto_core::memory::note::{Memory, parse_memory};
use banto_core::memory::sync::{Change, Found, Side};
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
    /// These two only a sync cares about: to it, a memory's name taken by a
    /// directory, or a file renamed to `<id>.MD`, is not a memory deleted.
    dirs: Vec<String>,
    /// Entries whose extension is `.md` in another case, of any kind.
    other_case: Vec<String>,
}

/// What [`ProjectMemory::apply`] did, by id.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// The file is now as the change wanted it, whether this call made it so
    /// or found it so.
    pub done: Vec<String>,
    /// Left as it was, because it is not what the change expected.
    pub skipped: Vec<String>,
}

/// A write or removal failed. No change after it was tried: every id in
/// neither list of `applied` is as it was.
#[derive(Debug, thiserror::Error)]
#[error("{source} (after {} done and {} skipped)", applied.done.len(), applied.skipped.len())]
pub struct ApplyError {
    pub applied: Applied,
    pub source: StoreError,
}

/// What a change finds where it is to be made.
enum Standing {
    AsWanted,
    AsExpected,
    Otherwise,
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

    /// Every memory file as its bytes, for a sync: nothing is parsed, and what
    /// cannot be read is said to be there.
    pub fn read_side(&self) -> Result<Side, StoreError> {
        let _lock = self.lock(Access::Shared)?;
        let listed = self.listed()?;
        let mut side: Side = listed
            .links
            .into_iter()
            .chain(listed.dirs)
            .chain(listed.other_case)
            .map(|stem| (stem, Found::Unreadable))
            .collect();
        for stem in listed.files {
            // A file gone since it was listed is not reported as absent: a
            // sync would read that as a deletion and pass it on.
            let found = fs::read(self.file(&stem)).map_or(Found::Unreadable, Found::File);
            side.insert(stem, found);
        }
        Ok(side)
    }

    /// Makes the changes of a sync, in order, under one exclusive lock. Each
    /// file's revision is checked just before it is written over or removed; one
    /// that is not as expected is skipped, and the others are still made.
    ///
    /// The order carries a dependency that the changes do not say: a conflict
    /// writes a copy before it writes over the original. So a failure ends the
    /// run, and once a new file is skipped no later file is written over.
    pub fn apply(&self, changes: &[Change]) -> Result<Applied, ApplyError> {
        self.apply_with(changes, |path, bytes| match bytes {
            Some(bytes) => write_file_atomic(path, bytes),
            None => retry(|| match fs::remove_file(path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            }),
        })
    }

    /// [`Self::apply`] with the writing done by the caller, for a test to fail.
    fn apply_with(
        &self,
        changes: &[Change],
        mut write: impl FnMut(&Path, Option<&[u8]>) -> io::Result<()>,
    ) -> Result<Applied, ApplyError> {
        let mut applied = Applied::default();
        let fail = |applied, source| ApplyError { applied, source };
        let _lock = match self.lock(Access::Exclusive) {
            Ok(lock) => lock,
            Err(source) => return Err(fail(applied, source)),
        };
        let mut a_new_file_skipped = false;
        for change in changes {
            let standing = match self.standing(change) {
                Ok(standing) => standing,
                Err(source) => return Err(fail(applied, source)),
            };
            let new = change.expect.is_none() && change.then.is_some();
            let writes_over = change.expect.is_some() && change.then.is_some();
            match standing {
                Standing::AsWanted => {}
                Standing::AsExpected if !(writes_over && a_new_file_skipped) => {
                    let path = self.file(&change.id);
                    if let Err(error) = write(&path, change.then.as_deref()) {
                        return Err(fail(applied, io_error(path)(error)));
                    }
                }
                Standing::AsExpected | Standing::Otherwise => {
                    a_new_file_skipped |= new;
                    applied.skipped.push(change.id.clone());
                    continue;
                }
            }
            applied.done.push(change.id.clone());
        }
        Ok(applied)
    }

    fn standing(&self, change: &Change) -> Result<Standing, StoreError> {
        let id = change.id.as_str();
        // An id from the other side is a file name banto did not choose.
        if validate_id(id).is_err() {
            return Ok(Standing::Otherwise);
        }
        let listed = self.listed()?;
        let present = if listed.files.iter().any(|stem| stem == id) {
            match fs::read(self.file(id)) {
                Ok(bytes) => Some(bytes),
                Err(_) => return Ok(Standing::Otherwise),
            }
        } else {
            // A case-insensitive volume would open another spelling's file
            // under this name. Refused on every system, as the stem or the
            // extension being in another case is.
            let mut taken = listed
                .files
                .iter()
                .chain(&listed.links)
                .chain(&listed.dirs)
                .chain(&listed.other_case);
            if taken.any(|stem| stem.eq_ignore_ascii_case(id)) {
                return Ok(Standing::Otherwise);
            }
            None
        };
        Ok(if present == change.then {
            Standing::AsWanted
        } else if present.map(|bytes| compute_revision(&bytes)) == change.expect {
            Standing::AsExpected
        } else {
            Standing::Otherwise
        })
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
            if name.starts_with(".tmp-") {
                continue;
            }
            let Some(stem) = name.strip_suffix(EXTENSION) else {
                let at = name.len().saturating_sub(EXTENSION.len());
                if let Some(end) = name.get(at..)
                    && end.eq_ignore_ascii_case(EXTENSION)
                {
                    listed.other_case.push(name[..at].to_string());
                }
                continue;
            };
            // Of the entry itself: a link is not followed.
            match entry.file_type() {
                Ok(kind) if kind.is_file() => listed.files.push(stem.to_string()),
                Ok(kind) if kind.is_dir() => listed.dirs.push(stem.to_string()),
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
pub(super) fn refuse_link(path: &Path) -> Result<(), StoreError> {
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

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use super::*;

    fn world() -> (tempfile::TempDir, ProjectMemory) {
        let temp = tempfile::tempdir().unwrap();
        let data_dir = DataDir::new(temp.path().join("data"));
        let memory = ProjectMemory::open(&data_dir, "p1").unwrap();
        fs::create_dir_all(memory.dir()).unwrap();
        (temp, memory)
    }

    fn put(memory: &ProjectMemory, id: &str, bytes: &[u8]) {
        fs::write(memory.path_of(id), bytes).unwrap();
    }

    fn change(id: &str, expect: Option<&[u8]>, then: Option<&[u8]>) -> Change {
        Change {
            id: id.to_string(),
            expect: expect.map(compute_revision),
            then: then.map(<[u8]>::to_vec),
        }
    }

    fn file(bytes: &[u8]) -> Found {
        Found::File(bytes.to_vec())
    }

    fn side(entries: &[(&str, Found)]) -> Side {
        entries
            .iter()
            .map(|(id, found)| (id.to_string(), found.clone()))
            .collect()
    }

    fn applied(done: &[&str], skipped: &[&str]) -> Applied {
        let owned = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect();
        Applied {
            done: owned(done),
            skipped: owned(skipped),
        }
    }

    fn request(id: Option<(&str, &[u8])>) -> SaveRequest {
        SaveRequest {
            id: id.map(|(id, _)| id.to_string()),
            expected_revision: id.map(|(_, bytes)| compute_revision(bytes)),
            title: "a session's".to_string(),
            description: "saved meanwhile".to_string(),
            content: "text".to_string(),
            tags: None,
            local_only: None,
        }
    }

    #[cfg(unix)]
    fn symlink_file(target: &Path, link: &Path) -> io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }

    #[cfg(windows)]
    fn symlink_file(target: &Path, link: &Path) -> io::Result<()> {
        std::os::windows::fs::symlink_file(target, link)
    }

    /// Windows needs Developer Mode or elevation for a symbolic link, which a
    /// machine running the tests may not have.
    fn linked(target: &Path, link: &Path) -> bool {
        symlink_file(target, link)
            .inspect_err(|error| eprintln!("SKIPPED (cannot create the link here: {error})"))
            .is_ok()
    }

    const BOM_CRLF: &[u8] = b"\xEF\xBB\xBF+++\r\ntitle = \"\xE6\x97\xA5\xE6\x9C\xAC\xE8\xAA\x9E\"\r\n+++\r\n\r\nbody\r\n";

    #[test]
    fn a_side_is_every_memory_file_as_bytes_under_the_name_the_directory_gives_it() {
        let (_temp, memory) = world();
        put(&memory, "Mixed", BOM_CRLF);
        put(&memory, "not-a-memory", b"\xFF\x00junk");
        fs::write(memory.dir().join("notes.txt"), b"x").unwrap();
        fs::write(memory.dir().join(".tmp-0123.md"), b"x").unwrap();
        fs::create_dir(memory.path_of("folder")).unwrap();
        assert_eq!(
            memory.read_side().unwrap(),
            side(&[
                ("Mixed", file(BOM_CRLF)),
                ("folder", Found::Unreadable),
                ("not-a-memory", file(b"\xFF\x00junk")),
            ])
        );
    }

    #[test]
    fn an_extension_in_another_case_is_not_a_memory_deleted() {
        let (_temp, memory) = world();
        fs::write(memory.dir().join("Upper.MD"), b"v1").unwrap();
        fs::write(memory.dir().join("mixed.Md"), b"v1").unwrap();
        fs::write(memory.dir().join("\u{65e5}a"), b"no extension").unwrap();
        assert_eq!(
            memory.read_side().unwrap(),
            side(&[("Upper", Found::Unreadable), ("mixed", Found::Unreadable)])
        );
        let got = memory
            .apply(&[
                change("Upper", None, Some(b"received")),
                change("mixed", Some(b"v1"), None),
            ])
            .unwrap();
        assert_eq!(got, applied(&[], &["Upper", "mixed"]));
        assert_eq!(fs::read(memory.dir().join("Upper.MD")).unwrap(), b"v1");
        let listed = memory.list(&ListRequest::default()).unwrap();
        assert_eq!((listed.items.len(), listed.skipped_corrupt), (0, 0));
    }

    /// The two names are one file on a case-insensitive volume.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_memory_beside_its_other_spelling_is_the_one_read() {
        let (_temp, memory) = world();
        put(&memory, "a", b"v1");
        fs::write(memory.dir().join("a.MD"), b"stray").unwrap();
        assert_eq!(memory.read_side().unwrap(), side(&[("a", file(b"v1"))]));
    }

    #[test]
    fn a_link_is_neither_read_nor_changed() {
        let (temp, memory) = world();
        let outside = temp.path().join("outside");
        fs::write(&outside, b"theirs").unwrap();
        if !linked(&outside, &memory.path_of("a")) {
            return;
        }
        assert_eq!(
            memory.read_side().unwrap(),
            side(&[("a", Found::Unreadable)])
        );
        for wanted in [
            change("a", Some(b"theirs"), Some(b"new")),
            change("a", Some(b"theirs"), None),
            change("a", None, Some(b"new")),
            change("a", None, Some(b"theirs")),
        ] {
            let got = memory.apply(std::slice::from_ref(&wanted)).unwrap();
            assert_eq!(got, applied(&[], &["a"]), "{wanted:?}");
        }
        assert!(memory.path_of("a").is_symlink());
        assert_eq!(fs::read(&outside).unwrap(), b"theirs");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_opened_is_there_and_left_alone() {
        use std::os::unix::fs::PermissionsExt as _;
        let (_temp, memory) = world();
        put(&memory, "a", b"old");
        fs::set_permissions(memory.path_of("a"), fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read(memory.path_of("a")).is_ok() {
            eprintln!("SKIPPED (this user reads a file without permission to)");
            return;
        }
        assert_eq!(
            memory.read_side().unwrap(),
            side(&[("a", Found::Unreadable)])
        );
        let got = memory.apply(&[change("a", Some(b"old"), None)]).unwrap();
        assert_eq!(got, applied(&[], &["a"]));
        assert!(memory.path_of("a").exists());
    }

    #[test]
    fn a_file_that_is_not_as_expected_is_skipped_and_the_others_are_changed() {
        let (_temp, memory) = world();
        put(&memory, "appeared", b"someone's");
        put(&memory, "edited", b"edited since");
        put(&memory, "kept", b"edited since");
        put(&memory, "removed", b"v1");
        put(&memory, "written", b"v1");
        fs::create_dir(memory.path_of("folder")).unwrap();
        let got = memory
            .apply(&[
                change("appeared", None, Some(b"received")),
                change("fresh", None, Some(b"received")),
                change("folder", None, Some(b"received")),
                change("edited", Some(b"v1"), Some(b"v2")),
                change("gone", Some(b"v1"), Some(b"v2")),
                change("written", Some(b"v1"), Some(b"v2")),
                change("kept", Some(b"v1"), None),
                change("removed", Some(b"v1"), None),
            ])
            .unwrap();
        // The new files that were skipped hold back every write over a file.
        assert_eq!(
            got,
            applied(
                &["fresh", "removed"],
                &["appeared", "folder", "edited", "gone", "written", "kept"]
            )
        );
        assert_eq!(
            memory.read_side().unwrap(),
            side(&[
                ("appeared", file(b"someone's")),
                ("edited", file(b"edited since")),
                ("folder", Found::Unreadable),
                ("fresh", file(b"received")),
                ("kept", file(b"edited since")),
                ("written", file(b"v1")),
            ])
        );
    }

    #[test]
    fn a_skipped_write_over_or_removal_holds_back_nothing() {
        let (_temp, memory) = world();
        put(&memory, "edited", b"edited since");
        put(&memory, "written", b"v1");
        let got = memory
            .apply(&[
                change("edited", Some(b"v1"), Some(b"v2")),
                change("gone", Some(b"v1"), Some(b"v2")),
                change("written", Some(b"v1"), Some(b"v2")),
            ])
            .unwrap();
        assert_eq!(got, applied(&["written"], &["edited", "gone"]));
        assert_eq!(fs::read(memory.path_of("written")).unwrap(), b"v2");
        assert!(!memory.path_of("gone").exists());
    }

    #[test]
    fn a_file_already_as_wanted_counts_as_done_and_is_not_written() {
        let (_temp, memory) = world();
        put(&memory, "a", b"v2");
        let changes = [
            change("copy", None, None),
            change("a", Some(b"v1"), Some(b"v2")),
            change("b", Some(b"v1"), None),
        ];
        let got = memory
            .apply_with(&changes, |path, _| panic!("wrote {}", path.display()))
            .unwrap();
        assert_eq!(got, applied(&["copy", "a", "b"], &[]));
    }

    #[test]
    fn a_session_saving_after_the_reading_keeps_what_it_saved() {
        let (_temp, memory) = world();
        let first = memory.save(request(None)).unwrap();
        let read = memory.read_side().unwrap();
        let Some(Found::File(seen)) = read.get(&first.id) else {
            panic!("{read:?}");
        };
        // The same words saved within a millisecond would be the same bytes.
        let update = SaveRequest {
            content: "changed".to_string(),
            ..request(Some((&first.id, seen)))
        };
        let saved = memory.save(update).unwrap();
        let after = fs::read(memory.path_of(&saved.id)).unwrap();
        for wanted in [
            change(&first.id, Some(seen), Some(b"received")),
            change(&first.id, Some(seen), None),
        ] {
            let got = memory.apply(&[wanted]).unwrap();
            assert_eq!(got, applied(&[], &[&first.id]));
            assert_eq!(fs::read(memory.path_of(&first.id)).unwrap(), after);
        }
    }

    #[test]
    fn a_stop_at_any_step_loses_nothing_and_a_second_run_finishes() {
        // The order of a conflict: the copy, then the original written over,
        // and a removal.
        let changes = [
            change("copy", None, Some(b"mine")),
            change("original", Some(b"mine"), Some(b"theirs")),
            change("dropped", Some(b"old"), None),
        ];
        let wanted = side(&[("copy", file(b"mine")), ("original", file(b"theirs"))]);
        for failing in 0..changes.len() {
            let (_temp, memory) = world();
            put(&memory, "original", b"mine");
            put(&memory, "dropped", b"old");
            let mut step = 0;
            let error = memory
                .apply_with(&changes, |path, bytes| {
                    step += 1;
                    if step > failing {
                        return Err(io::Error::from(io::ErrorKind::StorageFull));
                    }
                    match bytes {
                        Some(bytes) => write_file_atomic(path, bytes),
                        None => fs::remove_file(path),
                    }
                })
                .unwrap_err();
            assert_eq!(step, failing + 1, "nothing is tried after a failure");
            assert_eq!(error.applied.done.len(), failing);
            assert!(error.source.to_string().contains(&changes[failing].id));
            let now = memory.read_side().unwrap();
            assert!(
                now.values().any(|found| *found == file(b"mine")),
                "{failing}: {now:?}"
            );
            let again = memory.apply(&changes).unwrap();
            assert_eq!(again, applied(&["copy", "original", "dropped"], &[]));
            assert_eq!(memory.read_side().unwrap(), wanted);
        }
    }

    #[test]
    fn an_id_in_another_case_is_not_taken_for_the_file() {
        let (_temp, memory) = world();
        put(&memory, "Note", b"v1");
        let got = memory
            .apply(&[
                change("note", None, Some(b"received")),
                change("NOTE", Some(b"v1"), Some(b"received")),
                change("nOte", Some(b"v1"), None),
            ])
            .unwrap();
        assert_eq!(got, applied(&[], &["note", "NOTE", "nOte"]));
        assert_eq!(memory.read_side().unwrap(), side(&[("Note", file(b"v1"))]));
    }

    #[test]
    fn an_id_that_is_no_file_name_is_skipped() {
        let (temp, memory) = world();
        let got = memory
            .apply(&[
                change("../../../../out", None, Some(b"x")),
                change("a/b", None, Some(b"x")),
                change("CON", None, Some(b"x")),
            ])
            .unwrap();
        assert_eq!(got.done, Vec::<String>::new());
        assert_eq!(got.skipped.len(), 3);
        assert!(!temp.path().join("out.md").exists());
        assert_eq!(memory.read_side().unwrap(), Side::new());
    }

    #[test]
    fn the_bytes_given_are_the_bytes_written() {
        let (_temp, memory) = world();
        let got = memory.apply(&[change("a", None, Some(BOM_CRLF))]).unwrap();
        assert_eq!(got, applied(&["a"], &[]));
        assert_eq!(fs::read(memory.path_of("a")).unwrap(), BOM_CRLF);
    }

    #[test]
    fn a_session_saving_during_the_changes_waits_and_is_not_written_over() {
        let (_temp, memory) = world();
        let id = memory.save(request(None)).unwrap().id;
        let seen = fs::read(memory.path_of(&id)).unwrap();
        let received = [seen.as_slice(), b"received\n"].concat();
        let (writing, started) = mpsc::channel();
        thread::scope(|scope| {
            let (memory, id, seen) = (&memory, &id, &seen);
            let session = scope.spawn(move || {
                started.recv().unwrap();
                let new = memory.save(request(None));
                let update = memory.save(request(Some((id, seen))));
                (new, update)
            });
            memory
                .apply_with(&[change(id, Some(seen), Some(&received))], |path, bytes| {
                    writing.send(()).unwrap();
                    thread::sleep(Duration::from_millis(100));
                    assert!(!session.is_finished(), "a save did not wait");
                    write_file_atomic(path, bytes.unwrap())
                })
                .unwrap();
            let (new, update) = session.join().unwrap();
            assert!(memory.path_of(&new.unwrap().id).exists());
            assert!(
                matches!(
                    update,
                    Err(StoreError::Memory(MemoryError::RevisionMismatch { .. }))
                ),
                "{update:?}"
            );
        });
        assert_eq!(fs::read(memory.path_of(&id)).unwrap(), received);
    }
}
