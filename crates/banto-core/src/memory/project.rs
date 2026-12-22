//! Which project a directory is, decided from text: path rules, what a `.git`
//! file and a `commondir` file say, which directories get no memory, and the
//! `projects.toml` that gives each root its id.
//!
//! Paths are handled as strings, not `std::path`: `Path` reads a drive or a
//! share only when compiled for Windows, and these rules have to be testable
//! everywhere (`AGENTS.md` invariant 5).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::id::validate_id;

/// How the platform reads a path. The caller says which; nothing here asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathRules {
    /// Names differing only in case are one name (NTFS, APFS by default).
    pub fold_case: bool,
    /// Drives, shares, verbatim prefixes, and `\` as a separator.
    pub windows_prefixes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Anchor {
    Relative,
    /// `/`, or on Windows a `\` with no drive.
    Root,
    Drive(String),
    /// `\\server\share`, or a device or volume path.
    Share(String),
}

impl PathRules {
    fn separator(self) -> char {
        if self.windows_prefixes { '\\' } else { '/' }
    }

    fn split(self, path: &str) -> (Anchor, Vec<String>) {
        let unified = if self.windows_prefixes {
            path.replace('/', "\\")
        } else {
            path.to_string()
        };
        let (anchor, rest) = if self.windows_prefixes {
            split_windows_anchor(&unified)
        } else {
            match unified.strip_prefix('/') {
                Some(rest) => (Anchor::Root, rest),
                None => (Anchor::Relative, unified.as_str()),
            }
        };
        let mut names: Vec<String> = Vec::new();
        for name in rest.split(self.separator()) {
            match name {
                "" | "." => {}
                ".." => match names.last() {
                    Some(last) if last != ".." => {
                        names.pop();
                    }
                    // `..` at an anchor stays at the anchor.
                    _ if anchor != Anchor::Relative => {}
                    _ => names.push("..".to_string()),
                },
                _ => names.push(name.to_string()),
            }
        }
        (anchor, names)
    }

    fn join(self, anchor: &Anchor, names: &[String]) -> String {
        let separator = self.separator();
        let names = names.join(&separator.to_string());
        match anchor {
            Anchor::Relative if names.is_empty() => ".".to_string(),
            Anchor::Relative => names,
            Anchor::Root => format!("{separator}{names}"),
            Anchor::Drive(drive) => format!("{drive}\\{names}"),
            Anchor::Share(share) if names.is_empty() => share.clone(),
            Anchor::Share(share) => format!("{share}\\{names}"),
        }
    }

    /// One spelling of `path`, its case kept, so it still opens on a volume
    /// that does tell case apart.
    pub fn clean(self, path: &str) -> String {
        let (anchor, names) = self.split(path);
        self.join(&anchor, &names)
    }

    /// The spelling two paths are compared by. Not for opening files: see
    /// [`Self::clean`].
    pub fn normalize(self, path: &str) -> String {
        let clean = self.clean(path);
        if self.fold_case {
            clean.to_lowercase()
        } else {
            clean
        }
    }

    /// `path` as written in a file that lives in `base`.
    pub fn resolve(self, base: &str, path: &str) -> String {
        let (anchor, names) = self.split(path);
        match anchor {
            Anchor::Relative => self.clean(&format!("{base}{}{path}", self.separator())),
            // Windows reads `\x` on the drive or share it is standing on.
            Anchor::Root if self.windows_prefixes => match self.split(base).0 {
                anchor @ (Anchor::Drive(_) | Anchor::Share(_)) => self.join(&anchor, &names),
                _ => self.join(&Anchor::Root, &names),
            },
            anchor => self.join(&anchor, &names),
        }
    }

    pub fn is_filesystem_root(self, path: &str) -> bool {
        let (anchor, names) = self.split(path);
        anchor != Anchor::Relative && names.is_empty()
    }
}

/// `path` has only `\` separators. A verbatim drive or share reads as the plain
/// one, so `\\?\C:\x` and `C:\x` are one place; cutting `\\?\` off a string
/// would instead turn `\\?\UNC\server\share` into a relative `UNC\…`.
fn split_windows_anchor(path: &str) -> (Anchor, &str) {
    let drive = |text: &str| {
        let bytes = text.as_bytes();
        (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
            .then(|| text[..2].to_string())
    };
    if let Some(rest) = path.strip_prefix(r"\\?\") {
        if rest.len() >= 4 && rest.as_bytes()[..4].eq_ignore_ascii_case(br"UNC\") {
            return split_share(r"\\", &rest[4..], 2);
        }
        if let Some(letter) = drive(rest) {
            return (Anchor::Drive(letter), &rest[2..]);
        }
        return split_share(r"\\?\", rest, 1);
    }
    if let Some(rest) = path.strip_prefix(r"\\") {
        return split_share(r"\\", rest, 2);
    }
    if let Some(letter) = drive(path) {
        return (Anchor::Drive(letter), &path[2..]);
    }
    match path.strip_prefix('\\') {
        Some(rest) => (Anchor::Root, rest),
        None => (Anchor::Relative, path),
    }
}

/// The first `parts` names of `rest` belong to the anchor, after `prefix`.
fn split_share<'a>(prefix: &str, rest: &'a str, parts: usize) -> (Anchor, &'a str) {
    let end = rest
        .match_indices('\\')
        .nth(parts - 1)
        .map_or(rest.len(), |(at, _)| at);
    let share = format!("{prefix}{}", &rest[..end]);
    (Anchor::Share(share), &rest[end..])
}

/// The directory a `.git` *file* points to, as written. Git ends the line with
/// a newline; spaces inside the path are part of it.
pub fn parse_gitdir_file(content: &str) -> Option<&str> {
    let path = content
        .strip_prefix("gitdir:")?
        .trim_start_matches(' ')
        .trim_end_matches(['\r', '\n']);
    (!path.is_empty()).then_some(path)
}

/// What a git directory's `commondir` file says, as written: relative to that
/// git directory. Only a linked worktree has one; a submodule does not.
pub fn parse_commondir_file(content: &str) -> Option<&str> {
    let path = content.trim_end_matches(['\r', '\n']);
    (!path.is_empty()).then_some(path)
}

/// The project root of a worktree whose resolved common directory is
/// `common_dir`: the checkout holding it when it is a `.git`, and the directory
/// itself when the repository is bare, whose parent holds unrelated things.
pub fn root_of_common_dir(common_dir: &str, rules: PathRules) -> String {
    let (anchor, mut names) = rules.split(common_dir);
    let is_dot_git = names.last().is_some_and(|name| {
        name == ".git" || (rules.fold_case && name.eq_ignore_ascii_case(".git"))
    });
    if is_dot_git {
        names.pop();
    }
    rules.join(&anchor, &names)
}

/// Why a directory gets no memory: it would be shared by everything below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exclusion {
    FilesystemRoot,
    /// The home directory, unless it is itself a repository.
    HomeWithoutGit,
}

pub fn exclusion(
    root: &str,
    is_git_repo: bool,
    home: Option<&str>,
    rules: PathRules,
) -> Option<Exclusion> {
    if rules.is_filesystem_root(root) {
        return Some(Exclusion::FilesystemRoot);
    }
    let is_home = home.is_some_and(|home| rules.normalize(home) == rules.normalize(root));
    (!is_git_repo && is_home).then_some(Exclusion::HomeWithoutGit)
}

pub const PROJECT_INDEX_VERSION: u32 = 1;

/// `projects.toml`. Keyed by id, with the root as a value: a Windows path as a
/// table key is quoting nobody can edit by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectIndex {
    pub version: u32,
    #[serde(default)]
    pub projects: BTreeMap<String, ProjectEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectEntry {
    pub root: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_namespace: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectIndexError {
    Toml(String),
    UnsupportedVersion(u32),
    /// An id that may not be a directory name.
    InvalidProjectId(String),
}

impl std::fmt::Display for ProjectIndexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Toml(message) => write!(f, "projects.toml: {message}"),
            Self::UnsupportedVersion(version) => {
                write!(
                    f,
                    "projects.toml has version {version}, which this banto does not read"
                )
            }
            Self::InvalidProjectId(id) => write!(f, "projects.toml: invalid project id {id:?}"),
        }
    }
}

impl std::error::Error for ProjectIndexError {}

impl Default for ProjectIndex {
    fn default() -> Self {
        Self {
            version: PROJECT_INDEX_VERSION,
            projects: BTreeMap::new(),
        }
    }
}

impl ProjectIndex {
    pub fn parse(text: &str) -> Result<Self, ProjectIndexError> {
        let index: Self =
            toml::from_str(text).map_err(|error| ProjectIndexError::Toml(error.to_string()))?;
        if index.version != PROJECT_INDEX_VERSION {
            return Err(ProjectIndexError::UnsupportedVersion(index.version));
        }
        // The id becomes a directory name, and the file can be edited by hand.
        match index.projects.keys().find(|id| validate_id(id).is_err()) {
            Some(id) => Err(ProjectIndexError::InvalidProjectId(id.clone())),
            None => Ok(index),
        }
    }

    pub fn format(&self) -> Result<String, ProjectIndexError> {
        toml::to_string(self).map_err(|error| ProjectIndexError::Toml(error.to_string()))
    }

    /// The id of the project at `root`. Of two entries for one root the lower
    /// id wins, which for banto's own ids is the older.
    pub fn find_by_root(&self, root: &str, rules: PathRules) -> Option<&str> {
        let root = rules.normalize(root);
        self.projects
            .iter()
            .find(|(_, entry)| rules.normalize(&entry.root) == root)
            .map(|(id, _)| id.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNIX: PathRules = PathRules {
        fold_case: false,
        windows_prefixes: false,
    };
    const MAC: PathRules = PathRules {
        fold_case: true,
        windows_prefixes: false,
    };
    const WINDOWS: PathRules = PathRules {
        fold_case: true,
        windows_prefixes: true,
    };

    #[test]
    fn normalizes_unix_paths() {
        assert_eq!(UNIX.normalize("/a//b/./c/../"), "/a/b");
        assert_eq!(UNIX.normalize("/.."), "/");
        assert_eq!(UNIX.normalize("/A"), "/A");
        assert_eq!(MAC.normalize("/Users/A"), "/users/a");
        assert_eq!(UNIX.normalize(r"/a\b"), r"/a\b");
        assert_eq!(UNIX.clean("../a/.."), "..");
    }

    #[test]
    fn normalizes_windows_paths() {
        for same in [
            r"C:\Code\App",
            r"\\?\C:\Code\App\",
            "c:/code/app",
            r"\\?\c:\CODE\.\app",
        ] {
            assert_eq!(WINDOWS.normalize(same), r"c:\code\app", "{same}");
        }
        for same in [
            r"\\Server\Share\x",
            r"\\?\UNC\server\share\x\",
            "//server/share/x",
        ] {
            assert_eq!(WINDOWS.normalize(same), r"\\server\share\x", "{same}");
        }
        assert_eq!(WINDOWS.clean(r"\\?\UNC\Server\Share\.."), r"\\Server\Share");
        assert_eq!(WINDOWS.clean(r"C:\"), r"C:\");
        assert_eq!(WINDOWS.clean(r"C:\a\..\.."), r"C:\");
        assert_eq!(WINDOWS.clean(r"\\?\Volume{ab}\x"), r"\\?\Volume{ab}\x");
    }

    #[test]
    fn resolves_what_a_git_file_names() {
        assert_eq!(
            UNIX.resolve("/code/wt", "../app/.git/worktrees/wt"),
            "/code/app/.git/worktrees/wt"
        );
        assert_eq!(UNIX.resolve("/code/wt", "/abs/.git"), "/abs/.git");
        assert_eq!(
            WINDOWS.resolve(r"C:\code\wt", "C:/code/App/.git/worktrees/wt"),
            r"C:\code\App\.git\worktrees\wt"
        );
        assert_eq!(WINDOWS.resolve(r"C:\code\wt", r"\repo"), r"C:\repo");
        assert_eq!(WINDOWS.resolve(r"\\s\h\wt", r"..\app"), r"\\s\h\app");
    }

    #[test]
    fn parses_git_files() {
        assert_eq!(parse_gitdir_file("gitdir: /a b/.git\n"), Some("/a b/.git"));
        assert_eq!(parse_gitdir_file("gitdir: ../x\r\n"), Some("../x"));
        assert_eq!(parse_gitdir_file("gitdir: \n"), None);
        assert_eq!(parse_gitdir_file("ref: refs/heads/main\n"), None);
        assert_eq!(parse_commondir_file("../..\r\n"), Some("../.."));
        assert_eq!(parse_commondir_file("\n"), None);
    }

    #[test]
    fn a_worktree_belongs_to_the_checkout_that_holds_its_git_directory() {
        let gitdir = "/code/app/.git/worktrees/wt";
        let common = UNIX.resolve(gitdir, parse_commondir_file("../..\n").unwrap());
        assert_eq!(common, "/code/app/.git");
        assert_eq!(root_of_common_dir(&common, UNIX), "/code/app");
    }

    #[test]
    fn a_bare_repository_is_its_own_root() {
        let common = UNIX.resolve("/code/repo.git/worktrees/wt", "../..");
        assert_eq!(root_of_common_dir(&common, UNIX), "/code/repo.git");
        assert_eq!(root_of_common_dir(r"C:\app\.GIT", WINDOWS), r"C:\app");
        assert_eq!(root_of_common_dir("/app/.GIT", UNIX), "/app/.GIT");
    }

    #[test]
    fn excludes_filesystem_roots_and_a_home_that_is_no_repository() {
        for (root, rules) in [
            ("/", UNIX),
            (r"C:\", WINDOWS),
            (r"\\?\C:\", WINDOWS),
            (r"\\server\share", WINDOWS),
            (r"\\?\UNC\server\share\", WINDOWS),
        ] {
            assert_eq!(
                exclusion(root, true, None, rules),
                Some(Exclusion::FilesystemRoot),
                "{root}"
            );
        }
        let home = Some("/home/u");
        assert_eq!(
            exclusion("/home/u/", false, home, UNIX),
            Some(Exclusion::HomeWithoutGit)
        );
        assert_eq!(exclusion("/home/u", true, home, UNIX), None);
        assert_eq!(exclusion("/home/u/project", false, home, UNIX), None);
        assert_eq!(exclusion("/home/u", false, None, UNIX), None);
        assert_eq!(
            exclusion(r"\\?\C:\Users\U", false, Some(r"c:\users\u"), WINDOWS),
            Some(Exclusion::HomeWithoutGit)
        );
    }

    #[test]
    fn projects_toml_round_trips_and_finds_a_root() {
        let mut index = ProjectIndex::default();
        let entry = |root: &str| ProjectEntry {
            root: root.to_string(),
            remote_namespace: None,
        };
        index
            .projects
            .insert("01B".to_string(), entry(r"C:\Code\App"));
        index
            .projects
            .insert("01A".to_string(), entry("/code/\"quoted\" 日本語"));
        let text = index.format().unwrap();
        assert!(text.starts_with("version = 1\n"), "{text}");
        assert_eq!(ProjectIndex::parse(&text).unwrap(), index);
        assert_eq!(index.find_by_root(r"\\?\C:\code\app", WINDOWS), Some("01B"));
        assert_eq!(index.find_by_root("/code/other", UNIX), None);
        index
            .projects
            .insert("01C".to_string(), entry(r"c:\code\app"));
        assert_eq!(index.find_by_root(r"C:\code\app", WINDOWS), Some("01B"));
    }

    #[test]
    fn projects_toml_is_lenient_inside_an_entry_and_strict_about_ids_and_version() {
        let parsed = ProjectIndex::parse(
            "version = 1\n[projects.p]\nroot = \"/a\"\nremote_namespace = \"n\"\nlater = 3\n",
        )
        .unwrap();
        assert_eq!(parsed.projects["p"].remote_namespace.as_deref(), Some("n"));
        assert_eq!(
            ProjectIndex::parse("version = 1\n").unwrap(),
            ProjectIndex::default()
        );
        assert_eq!(
            ProjectIndex::parse("version = 2\n"),
            Err(ProjectIndexError::UnsupportedVersion(2))
        );
        assert_eq!(
            ProjectIndex::parse("version = 1\n[projects.\"../x\"]\nroot = \"/a\"\n"),
            Err(ProjectIndexError::InvalidProjectId("../x".to_string()))
        );
        assert!(matches!(
            ProjectIndex::parse(""),
            Err(ProjectIndexError::Toml(_))
        ));
    }
}
