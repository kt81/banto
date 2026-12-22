//! Which project a directory is, found by reading `.git` as git lays it out, and
//! the id `projects.toml` gives that project's root. No `git` process is run.

use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use banto_core::memory::project::{
    Exclusion, PathRules, ProjectEntry, ProjectIndex, exclusion, parse_commondir_file,
    parse_gitdir_file, root_of_common_dir,
};

use super::files::{Access, LOCK_WAIT, lock, lock_if_present, write_file_atomic};
use super::{StoreError, io_error, new_id, path_rules};
use crate::data_dir::DataDir;

/// Far more than a path; a `.git` or `commondir` file longer than this is cut
/// and then does not resolve.
const GIT_FILE_LIMIT: u64 = 64 * 1024;

/// What a directory is, before any id is looked up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectLocation {
    Project {
        /// Canonical, as [`PathRules::clean`] spells it.
        root: String,
        is_git_repo: bool,
    },
    Excluded(Exclusion),
    /// Nothing there, or not a directory.
    NotADirectory,
}

/// A directory's project, with its id.
#[derive(Debug)]
pub enum ProjectResolution {
    Resolved { project_id: String, root: String },
    Excluded(Exclusion),
    NotADirectory,
    Failed(StoreError),
}

/// A directory's project as `projects.toml` has it, without registering anything.
#[derive(Debug)]
pub enum ProjectLookup {
    Registered {
        project_id: String,
        root: String,
    },
    /// A project, which no id has been given: `projects.toml` or the directories
    /// above it are not there, or hold no entry for the root.
    NotRegistered {
        root: String,
    },
    Excluded(Exclusion),
    NotADirectory,
}

/// What [`record_remote_namespace`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NamespaceRecord {
    /// The project has it now, or had it already.
    Recorded,
    /// The project has this other one, which stays: a person may have written it.
    Another(String),
    /// `projects.toml` has no project of that id.
    NoProject,
}

/// The folder a project's memories are synced to, if `projects.toml` names one.
pub fn remote_namespace(
    data_dir: &DataDir,
    project_id: &str,
) -> Result<Option<String>, StoreError> {
    let _shared = lock_if_present(
        &data_dir.project_index_lock_path(),
        Access::Shared,
        LOCK_WAIT,
    )?;
    let index = read_index(&data_dir.project_index_path())?;
    Ok(index
        .projects
        .get(project_id)
        .and_then(|entry| entry.remote_namespace.clone()))
}

/// Names `namespace` as the project's `remote_namespace` in `projects.toml`, if
/// it names none. The file is not written otherwise.
pub fn record_remote_namespace(
    data_dir: &DataDir,
    project_id: &str,
    namespace: &str,
) -> Result<NamespaceRecord, StoreError> {
    let dir = data_dir.memories_dir();
    fs::create_dir_all(&dir).map_err(io_error(dir))?;
    let path = data_dir.project_index_path();
    let _exclusive = lock(
        &data_dir.project_index_lock_path(),
        Access::Exclusive,
        LOCK_WAIT,
    )?;
    let mut index = read_index(&path)?;
    let Some(entry) = index.projects.get_mut(project_id) else {
        return Ok(NamespaceRecord::NoProject);
    };
    match &entry.remote_namespace {
        Some(recorded) if recorded == namespace => Ok(NamespaceRecord::Recorded),
        Some(recorded) => Ok(NamespaceRecord::Another(recorded.clone())),
        None => {
            entry.remote_namespace = Some(namespace.to_string());
            write_file_atomic(&path, index.format()?.as_bytes()).map_err(io_error(path))?;
            Ok(NamespaceRecord::Recorded)
        }
    }
}

/// The project of `cwd`, registering its root in `projects.toml` if it is new.
pub fn resolve_or_register_project(data_dir: &DataDir, cwd: &Path) -> ProjectResolution {
    resolve_or_register_project_with_home(data_dir, cwd, dirs::home_dir().as_deref())
}

/// [`resolve_or_register_project`] with the home directory named by the caller.
pub fn resolve_or_register_project_with_home(
    data_dir: &DataDir,
    cwd: &Path,
    home: Option<&Path>,
) -> ProjectResolution {
    let root = match locate_project(cwd, home) {
        Ok(ProjectLocation::Project { root, .. }) => root,
        Ok(ProjectLocation::Excluded(why)) => return ProjectResolution::Excluded(why),
        Ok(ProjectLocation::NotADirectory) => return ProjectResolution::NotADirectory,
        Err(error) => return ProjectResolution::Failed(error),
    };
    match register(data_dir, &root, path_rules()) {
        Ok(project_id) => ProjectResolution::Resolved { project_id, root },
        Err(error) => ProjectResolution::Failed(error),
    }
}

/// [`resolve_or_register_project`] for a reader: finds what it finds and makes
/// nothing, neither `projects.toml`, nor its directory, nor its lock file. The
/// lock is taken only if its file is there.
pub fn lookup_project(data_dir: &DataDir, cwd: &Path) -> Result<ProjectLookup, StoreError> {
    lookup_project_with_home(data_dir, cwd, dirs::home_dir().as_deref())
}

/// [`lookup_project`] with the home directory named by the caller.
pub fn lookup_project_with_home(
    data_dir: &DataDir,
    cwd: &Path,
    home: Option<&Path>,
) -> Result<ProjectLookup, StoreError> {
    let root = match locate_project(cwd, home)? {
        ProjectLocation::Project { root, .. } => root,
        ProjectLocation::Excluded(why) => return Ok(ProjectLookup::Excluded(why)),
        ProjectLocation::NotADirectory => return Ok(ProjectLookup::NotADirectory),
    };
    let _shared = lock_if_present(
        &data_dir.project_index_lock_path(),
        Access::Shared,
        LOCK_WAIT,
    )?;
    Ok(
        match read_index(&data_dir.project_index_path())?.find_by_root(&root, path_rules()) {
            Some(id) => ProjectLookup::Registered {
                project_id: id.to_string(),
                root,
            },
            None => ProjectLookup::NotRegistered { root },
        },
    )
}

/// Writes nothing. An error means the answer could not be found out; it is not
/// answered with a guess, which would give one project a second id.
pub fn locate_project(cwd: &Path, home: Option<&Path>) -> Result<ProjectLocation, StoreError> {
    match fs::metadata(cwd) {
        Ok(found) if found.is_dir() => {}
        Ok(_) => return Ok(ProjectLocation::NotADirectory),
        Err(error) if is_absent(&error) => return Ok(ProjectLocation::NotADirectory),
        Err(error) => return Err(io_error(cwd)(error)),
    }
    let rules = path_rules();
    let cwd = fs::canonicalize(cwd).map_err(io_error(cwd))?;
    let (root, is_git_repo) = find_root(&cwd, rules)?;
    let root = canonical_or_as_given(root);
    let root = rules.clean(utf8(&root)?);
    // The home goes through what the root went through, or a symlinked home
    // would not be seen to be the home.
    let home = home
        .map(|home| canonical_or_as_given(home.to_path_buf()))
        .and_then(|home| home.to_str().map(|home| rules.clean(home)));
    Ok(
        match exclusion(&root, is_git_repo, home.as_deref(), rules) {
            Some(why) => ProjectLocation::Excluded(why),
            None => ProjectLocation::Project { root, is_git_repo },
        },
    )
}

/// The project root of the canonical directory `cwd`, and whether a `.git` said
/// so.
fn find_root(cwd: &Path, rules: PathRules) -> Result<(PathBuf, bool), StoreError> {
    for dir in cwd.ancestors() {
        let dot_git = dir.join(".git");
        match fs::metadata(&dot_git) {
            Ok(found) if found.is_dir() => return Ok((dir.to_path_buf(), true)),
            Ok(found) if found.is_file() => {
                return Ok((root_of_git_file(dir, &dot_git, rules)?, true));
            }
            Ok(_) => {}
            Err(error) if is_absent(&error) => {}
            Err(error) => return Err(io_error(dot_git)(error)),
        }
    }
    Ok((cwd.to_path_buf(), false))
}

/// The root of the checkout at `dir`, whose `.git` is a file. A linked worktree
/// belongs to its repository. Everything else, a submodule or a file that leads
/// nowhere, is a project of its own at `dir`.
///
/// A `.git` file arrives with whatever a person unpacks or copies, so what it
/// says is not enough to hand `dir` another project's memory: the repository
/// has to say so too, as [`is_worktree_of`] reads it.
fn root_of_git_file(dir: &Path, dot_git: &Path, rules: PathRules) -> Result<PathBuf, StoreError> {
    let own = || Ok(dir.to_path_buf());
    let Some(content) = read_git_file(dot_git)? else {
        return own();
    };
    let Some(gitdir) = parse_gitdir_file(&content) else {
        return own();
    };
    let Some(gitdir) = canonical_if_there(&dir.join(gitdir))? else {
        return own();
    };
    let Some(content) = read_git_file(&gitdir.join("commondir"))? else {
        return own();
    };
    let Some(common) = parse_commondir_file(&content) else {
        return own();
    };
    let Some(common) = canonical_if_there(&gitdir.join(common))? else {
        return own();
    };
    if !is_worktree_of(&common, &gitdir, dot_git)? {
        return own();
    }
    Ok(PathBuf::from(root_of_common_dir(utf8(&common)?, rules)))
}

/// Whether `gitdir` is the one `common` keeps for the worktree whose `.git`
/// file is `dot_git`. Both halves are needed: a git directory outside
/// `<common>/worktrees` can name any repository as its own, and one inside
/// belongs to the checkout its `gitdir` file names and no other. Git writes
/// that file in every linked worktree, its path relative to `gitdir` under
/// `worktree.useRelativePaths`.
fn is_worktree_of(common: &Path, gitdir: &Path, dot_git: &Path) -> Result<bool, StoreError> {
    if gitdir.parent() != Some(common.join("worktrees").as_path()) {
        return Ok(false);
    }
    let Some(content) = read_git_file(&gitdir.join("gitdir"))? else {
        return Ok(false);
    };
    // One line holding a path, as `commondir` is.
    let Some(back) = parse_commondir_file(&content) else {
        return Ok(false);
    };
    // `dot_git` is left as it is, under a directory already canonical, so that
    // a `.git` that is a link to a worktree's own does not pass for it.
    Ok(canonical_if_there(&gitdir.join(back))?.is_some_and(|back| back == dot_git))
}

/// Canonicalised by the filesystem, not by text: `..` after a symlink leads
/// somewhere else than the spelling suggests. `None` when nothing is there; any
/// other failure is an error, not an answer.
fn canonical_if_there(path: &Path) -> Result<Option<PathBuf>, StoreError> {
    match fs::canonicalize(path) {
        Ok(path) => Ok(Some(path)),
        Err(error) if is_absent(&error) => Ok(None),
        Err(error) => Err(io_error(path)(error)),
    }
}

/// `None` for a file that is not there or is not text.
fn read_git_file(path: &Path) -> Result<Option<String>, StoreError> {
    let mut bytes = Vec::new();
    match File::open(path).and_then(|file| file.take(GIT_FILE_LIMIT).read_to_end(&mut bytes)) {
        Ok(_) => Ok(String::from_utf8(bytes).ok()),
        Err(error) if is_absent(&error) => Ok(None),
        Err(error) => Err(io_error(path)(error)),
    }
}

/// Whether the error says there is nothing at the path, or could be nothing.
fn is_absent(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound
            | io::ErrorKind::NotADirectory
            | io::ErrorKind::InvalidInput
            | io::ErrorKind::InvalidFilename
    )
}

fn canonical_or_as_given(path: PathBuf) -> PathBuf {
    fs::canonicalize(&path).unwrap_or(path)
}

fn utf8(path: &Path) -> Result<&str, StoreError> {
    path.to_str()
        .ok_or_else(|| StoreError::NonUtf8Path(path.to_path_buf()))
}

/// The id of the project at `root`, new if `projects.toml` has none for it.
fn register(data_dir: &DataDir, root: &str, rules: PathRules) -> Result<String, StoreError> {
    let dir = data_dir.memories_dir();
    fs::create_dir_all(&dir).map_err(io_error(dir))?;
    let path = data_dir.project_index_path();
    let lock_path = data_dir.project_index_lock_path();
    {
        let _shared = lock(&lock_path, Access::Shared, LOCK_WAIT)?;
        if let Some(id) = read_index(&path)?.find_by_root(root, rules) {
            return Ok(id.to_string());
        }
    }
    let _exclusive = lock(&lock_path, Access::Exclusive, LOCK_WAIT)?;
    // Read again: another process may have registered it between the two locks.
    let mut index = read_index(&path)?;
    if let Some(id) = index.find_by_root(root, rules) {
        return Ok(id.to_string());
    }
    let id = loop {
        let (id, _) = new_id()?;
        if !index.projects.contains_key(&id) {
            break id;
        }
    };
    index.projects.insert(
        id.clone(),
        ProjectEntry {
            root: root.to_string(),
            remote_namespace: None,
        },
    );
    write_file_atomic(&path, index.format()?.as_bytes()).map_err(io_error(path))?;
    Ok(id)
}

fn read_index(path: &Path) -> Result<ProjectIndex, StoreError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(ProjectIndex::parse(&text)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(ProjectIndex::default()),
        Err(error) => Err(io_error(path)(error)),
    }
}
