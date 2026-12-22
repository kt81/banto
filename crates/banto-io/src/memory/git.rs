//! One Git repository, through the `git` program, for `banto memory sync`.
//!
//! The clone is bare and everything is plumbing (`ls-tree`, `cat-file`,
//! `hash-object`, `mktree`, `commit-tree`, `push`): nothing is ever checked out.
//! A checkout would bring back line-ending conversion, `.gitattributes`, names
//! that differ only in case, and names Windows cannot create. A tree is rebuilt
//! with `mktree` rather than through an index, so that entries banto does not
//! own keep their bytes and no case-folding or name protection touches them.
//!
//! The operator's configuration supplies credentials, SSH settings and the name
//! and address on a commit, and must not change anything else, so each call
//! overrides what could ([`overrides`]) and starts from a filtered environment
//! ([`keeps_variable`]).

use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use banto_core::memory::sync::{Change, Found, Side};

use crate::codex_catalog::resolve_program;

const BRANCH_REF: &str = "refs/heads/main";
/// Where the clone keeps what it last fetched, so that the next fetch only
/// transfers what is new.
const TRACKING_REF: &str = "refs/remotes/sync/main";
/// The remote a push goes to, defined only on its command line.
const PUSH_REMOTE: &str = "banto-sync";

/// How long one call that uses the network may run when nobody can be asked.
const NETWORK_TIMEOUT: Duration = Duration::from_secs(60);
/// How long the pipes are read after `git` has exited. An SSH connection kept
/// open for reuse holds stderr long after; stdout is `git`'s own.
const STDERR_GRACE: Duration = Duration::from_millis(500);
const STDOUT_GRACE: Duration = Duration::from_secs(30);

/// What became of a push.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pushed {
    Done,
    /// The branch is no longer where the commit was made from.
    Behind,
}

/// Why a repository could not be used. The text is `git`'s own, with any
/// password in a URL taken out.
#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("there is no `git` program to run: {0}")]
    NoGit(String),
    #[error("cannot reach the repository, or no access to it: {0}")]
    Unreachable(String),
    #[error("the repository has branches or tags but no `main`: {0}")]
    NotBantos(String),
    #[error("`git` did not finish in time and was stopped: {0}")]
    TimedOut(String),
    #[error("Git has no name and address to put on a commit: {0}")]
    NoIdentity(String),
    /// A push whose answer never came, to a branch that has moved on since.
    #[error("the send may or may not have arrived, and the repository has moved on since: {0}")]
    MaybeSent(String),
    #[error("{0}")]
    Other(String),
}

/// One repository that memories are kept in alike. A trait so that what calls
/// it can be tested without `git`.
pub trait SyncRepository {
    /// Would [`Self::commit`] have a name and an address? Asked after a fetch,
    /// before anything that ends in a commit is shown or done.
    fn identity(&self) -> Result<(), GitError>;
    /// Fetches. The head of `main`, `None` for a repository with no ref at all.
    fn fetch(&self) -> Result<Option<String>, GitError>;
    /// Is `ancestor` in the history of `head`? Unknown commits: false.
    fn contains(&self, head: &str, ancestor: &str) -> Result<bool, GitError>;
    /// The bytes of the plain file `name` at the root, `None` if there is none.
    fn root_file(&self, commit: &str, name: &str) -> Result<Option<Vec<u8>>, GitError>;
    /// The `<id>.md` entries of the folder `namespace` (`/` separated); a link
    /// or anything not a plain file is [`Found::Unreadable`].
    fn read_folder(&self, commit: &str, namespace: &str) -> Result<Side, GitError>;
    /// A commit on `parent` with `changes` made in the folder, and `marker`
    /// (name, bytes) written at the root if given. Every other entry is kept.
    fn commit(
        &self,
        parent: Option<&str>,
        namespace: &str,
        changes: &[Change],
        marker: Option<(&str, &[u8])>,
        message: &str,
    ) -> Result<String, GitError>;
    /// Pushes `commit` to `main` if it is still at `parent`; never forced.
    fn push(&self, parent: Option<&str>, commit: &str) -> Result<Pushed, GitError>;
}

/// How `git` is started: the program, the environment it inherits from, and
/// whether anyone is there to answer a prompt.
#[derive(Debug, Clone)]
struct Runner {
    program: OsString,
    inherited: Vec<(OsString, OsString)>,
    interactive: bool,
    timeout: Duration,
}

impl Runner {
    fn new(interactive: bool) -> Self {
        Self {
            program: OsString::from("git"),
            inherited: std::env::vars_os().collect(),
            interactive,
            timeout: NETWORK_TIMEOUT,
        }
    }

    fn command(&self) -> Command {
        let path = self.variable("PATH");
        let program = match self.program.to_str() {
            Some(name) => resolve_program(name, path, self.variable("PATHEXT")),
            None => PathBuf::from(&self.program),
        };
        let mut command = Command::new(program);
        command.env_clear();
        for (name, value) in &self.inherited {
            if keeps_variable(name) {
                command.env(name, value);
            }
        }
        // The classification of a few failures reads git's words.
        command.env("LC_ALL", "C").env("LANGUAGE", "C");
        if !self.interactive {
            command
                .env("GIT_TERMINAL_PROMPT", "0")
                .env("GCM_INTERACTIVE", "never")
                .env("SSH_ASKPASS_REQUIRE", "never");
        }
        detach(&mut command, self.interactive);
        command
    }

    fn variable(&self, name: &str) -> Option<&OsStr> {
        self.inherited
            .iter()
            .find(|(key, _)| {
                key.to_str()
                    .is_some_and(|key| same_variable_name(key, name))
            })
            .map(|(_, value)| value.as_os_str())
    }

    /// Runs `command` with `input` on its stdin. `network` calls are the ones
    /// that are given a time limit.
    fn run(
        &self,
        mut command: Command,
        input: Option<Vec<u8>>,
        network: bool,
    ) -> Result<Output, GitError> {
        command
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                GitError::NoGit(error.to_string())
            } else {
                GitError::Other(format!("could not start `git`: {error}"))
            }
        })?;
        if let (Some(mut stdin), Some(input)) = (child.stdin.take(), input) {
            // On its own thread: `cat-file --batch` answers while it is still
            // being asked, and both pipes would fill.
            thread::spawn(move || {
                let _ = stdin.write_all(&input);
            });
        }
        let stdout = drain(child.stdout.take());
        let stderr = drain(child.stderr.take());
        let limit = (network && !self.interactive).then_some(self.timeout);
        let status = wait(&mut child, limit)?;
        // A stopped command's output is not used, and a process that outlived
        // the stop would hold the pipe.
        let grace = status.map_or(STDERR_GRACE, |_| STDOUT_GRACE);
        let (stdout, whole) = collect(&stdout, grace);
        let (stderr, _) = collect(&stderr, STDERR_GRACE);
        let stderr = scrub(String::from_utf8_lossy(&stderr).trim());
        let Some(status) = status else {
            return Err(GitError::TimedOut(stderr));
        };
        if !whole {
            return Err(GitError::Other(
                "`git` exited and its output did not end".to_string(),
            ));
        }
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    }
}

struct Output {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: String,
}

impl Output {
    fn words(&self) -> String {
        if self.stderr.is_empty() {
            format!("`git` ended with {}", self.status)
        } else {
            self.stderr.clone()
        }
    }

    fn success(self) -> Result<Output, GitError> {
        if self.status.success() {
            Ok(self)
        } else {
            Err(GitError::Other(self.words()))
        }
    }

    fn line(&self) -> String {
        String::from_utf8_lossy(&self.stdout).trim().to_string()
    }
}

/// [`SyncRepository`] over a bare clone of `url` at `clone`.
///
/// Nothing here keeps two processes off one clone: the caller holds the lock.
pub struct GitRepository {
    clone: PathBuf,
    url: String,
    runner: Runner,
}

impl GitRepository {
    /// `interactive`: whether prompts may reach a terminal. When false neither
    /// `git` nor `ssh` waits for input, and network calls have a time limit.
    pub fn new(clone: impl Into<PathBuf>, url: impl Into<String>, interactive: bool) -> Self {
        Self {
            clone: clone.into(),
            url: url.into(),
            runner: Runner::new(interactive),
        }
    }

    /// Drops every `GIT_*` variable of the process and sets these. For a test,
    /// which must keep the operator's configuration, and so their name, out.
    #[doc(hidden)]
    pub fn isolated(mut self, variables: &[(&str, &OsStr)]) -> Self {
        self.runner.inherited.retain(|(name, _)| {
            !name
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("GIT_")
        });
        for (name, value) in variables {
            self.runner
                .inherited
                .push((name.into(), value.to_os_string()));
        }
        self
    }

    fn git(&self) -> Command {
        let mut command = self.runner.command();
        let mut git_dir = OsString::from("--git-dir=");
        git_dir.push(&self.clone);
        overrides(&mut command, Some(&self.clone));
        command.arg(git_dir);
        command
    }

    fn local(&self, args: &[&str], input: Option<Vec<u8>>) -> Result<Output, GitError> {
        let mut command = self.git();
        command.args(args);
        self.runner.run(command, input, false)
    }

    /// Makes the bare clone, or completes one an earlier run was stopped in.
    fn prepare(&self) -> Result<(), GitError> {
        let mut command = self.runner.command();
        overrides(&mut command, Some(&self.clone));
        command.args([
            "init",
            "--quiet",
            "--bare",
            "--template=",
            "--object-format=sha1",
            "--initial-branch=main",
        ]);
        command.arg("--").arg(&self.clone);
        self.runner.run(command, None, false)?.success()?;
        // Left by a fetch that was killed, and would refuse every later one.
        // The caller's lock means no other banto is writing it.
        let _ = std::fs::remove_file(self.clone.join(format!("{TRACKING_REF}.lock")));
        Ok(())
    }

    /// A call to the remote, with ssh told not to ask if the operator has not
    /// said how ssh is run.
    fn remote(&self) -> Result<Command, GitError> {
        let mut command = self.git();
        let runner = &self.runner;
        if !runner.interactive
            && runner.variable("GIT_SSH_COMMAND").is_none()
            && runner.variable("GIT_SSH").is_none()
            && !self
                .local(&["config", "--get", "core.sshCommand"], None)?
                .status
                .success()
        {
            command.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
        }
        Ok(command)
    }

    /// Every ref of the remote with the object it names.
    fn remote_refs(&self) -> Result<Vec<(String, String)>, GitError> {
        // A URL that starts with `-` would be read as an option.
        if self.url.starts_with('-') {
            return Err(GitError::Other(
                "the repository URL starts with `-`".to_string(),
            ));
        }
        let mut command = self.remote()?;
        command.args(["ls-remote", "--quiet", "--", &self.url]);
        let output = self.runner.run(command, None, true)?;
        if !output.status.success() {
            return Err(GitError::Unreachable(output.words()));
        }
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .map(|(id, name)| (name.to_string(), id.to_string()))
            .collect())
    }

    fn remote_head(&self) -> Result<Option<String>, GitError> {
        let refs = self.remote_refs()?;
        if refs.is_empty() {
            return Ok(None);
        }
        match refs.iter().find(|(name, _)| name == BRANCH_REF) {
            Some((_, id)) => Ok(Some(id.clone())),
            None => Err(GitError::NotBantos(scrub(&self.url))),
        }
    }

    fn is_commit(&self, id: &str) -> Result<bool, GitError> {
        if !is_object_id(id) {
            return Ok(false);
        }
        let object = format!("{id}^{{commit}}");
        Ok(self
            .local(&["cat-file", "-e", &object], None)?
            .status
            .success())
    }

    /// The entries of a tree, named by a commit or a tree id.
    fn list(&self, tree: &str) -> Result<Vec<Entry>, GitError> {
        if !is_object_id(tree) {
            return Err(GitError::Other(format!("not an object id: {tree}")));
        }
        let output = self
            .local(&["ls-tree", "-z", "--full-tree", tree], None)?
            .success()?;
        output
            .stdout
            .split(|byte| *byte == 0)
            .filter(|record| !record.is_empty())
            .map(Entry::parse)
            .collect()
    }

    /// The entries of the folder at `path` under `root`, empty if it is not
    /// there.
    fn folder(&self, root: &[Entry], path: &[&str]) -> Result<Vec<Entry>, GitError> {
        let Some((first, rest)) = path.split_first() else {
            return Ok(root.to_vec());
        };
        match root.iter().find(|entry| entry.name == first.as_bytes()) {
            None => Ok(Vec::new()),
            Some(entry) if entry.kind == "tree" => self.folder(&self.list(&entry.id)?, rest),
            Some(_) => Err(GitError::Other(format!(
                "`{first}` in the repository is not a folder"
            ))),
        }
    }

    /// The contents of each blob, in the order asked, from one process.
    fn blobs(&self, ids: &[String]) -> Result<Vec<Vec<u8>>, GitError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut input = ids.join("\n");
        input.push('\n');
        let output = self
            .local(&["cat-file", "--batch"], Some(input.into_bytes()))?
            .success()?;
        let broken = || GitError::Other("unexpected output from `git cat-file`".to_string());
        let mut rest = output.stdout.as_slice();
        let mut blobs = Vec::with_capacity(ids.len());
        for _ in ids {
            let end = rest.iter().position(|b| *b == b'\n').ok_or_else(broken)?;
            let header = std::str::from_utf8(&rest[..end]).map_err(|_| broken())?;
            let size: usize = header
                .rsplit(' ')
                .next()
                .and_then(|size| size.parse().ok())
                .ok_or_else(broken)?;
            rest = &rest[end + 1..];
            // Each object is followed by one newline.
            if rest.len() <= size {
                return Err(broken());
            }
            blobs.push(rest[..size].to_vec());
            rest = &rest[size + 1..];
        }
        Ok(blobs)
    }

    fn write_blob(&self, bytes: &[u8]) -> Result<String, GitError> {
        let output = self
            .local(
                &["hash-object", "-w", "--no-filters", "--stdin"],
                Some(bytes.to_vec()),
            )?
            .success()?;
        Ok(output.line())
    }

    fn write_tree(&self, entries: &[Entry]) -> Result<String, GitError> {
        let mut input = Vec::new();
        for entry in entries {
            input.extend_from_slice(
                format!("{} {} {}\t", entry.mode, entry.kind, entry.id).as_bytes(),
            );
            input.extend_from_slice(&entry.name);
            input.push(0);
        }
        Ok(self
            .local(&["mktree", "-z"], Some(input))?
            .success()?
            .line())
    }

    /// `entries` with `edits` made in the folder at `path`, as a new tree's
    /// entries. A folder left with nothing is removed, as Git has no empty one.
    fn edit(
        &self,
        mut entries: Vec<Entry>,
        path: &[&str],
        edits: &[(Vec<u8>, Option<String>)],
    ) -> Result<Vec<Entry>, GitError> {
        let Some((first, rest)) = path.split_first() else {
            for (name, id) in edits {
                entries.retain(|entry| entry.name != *name);
                if let Some(id) = id {
                    entries.push(Entry::file(name.clone(), id.clone()));
                }
            }
            return Ok(entries);
        };
        let inside = self.folder(&entries, &[first])?;
        let inside = self.edit(inside, rest, edits)?;
        entries.retain(|entry| entry.name != first.as_bytes());
        if !inside.is_empty() {
            entries.push(Entry {
                mode: "040000".to_string(),
                kind: "tree".to_string(),
                id: self.write_tree(&inside)?,
                name: first.as_bytes().to_vec(),
            });
        }
        Ok(entries)
    }
}

impl SyncRepository for GitRepository {
    fn identity(&self) -> Result<(), GitError> {
        for name in ["GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"] {
            let output = self.local(&["var", name], None)?;
            if !output.status.success() {
                return Err(GitError::NoIdentity(output.words()));
            }
        }
        Ok(())
    }

    fn fetch(&self) -> Result<Option<String>, GitError> {
        self.prepare()?;
        if self.remote_head()?.is_none() {
            return Ok(None);
        }
        // `+` moves this clone's own note of the remote, which a repository that
        // was made anew would otherwise refuse. Nothing on the remote changes.
        let refspec = format!("+{BRANCH_REF}:{TRACKING_REF}");
        let mut command = self.remote()?;
        command.args(["fetch", "--quiet", "--no-tags", "--", &self.url, &refspec]);
        let output = self.runner.run(command, None, true)?;
        if !output.status.success() {
            return Err(GitError::Unreachable(output.words()));
        }
        // Read back, as the branch may have moved on since it was listed.
        let fetched = self
            .local(&["rev-parse", "--verify", TRACKING_REF], None)?
            .success()?
            .line();
        Ok(Some(fetched))
    }

    fn contains(&self, head: &str, ancestor: &str) -> Result<bool, GitError> {
        if !self.is_commit(head)? || !self.is_commit(ancestor)? {
            return Ok(false);
        }
        let output = self.local(&["merge-base", "--is-ancestor", ancestor, head], None)?;
        match output.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(GitError::Other(output.words())),
        }
    }

    fn root_file(&self, commit: &str, name: &str) -> Result<Option<Vec<u8>>, GitError> {
        let root = self.list(commit)?;
        let Some(entry) = root
            .iter()
            .find(|entry| entry.name == name.as_bytes() && entry.is_plain_file())
        else {
            return Ok(None);
        };
        Ok(self.blobs(std::slice::from_ref(&entry.id))?.pop())
    }

    fn read_folder(&self, commit: &str, namespace: &str) -> Result<Side, GitError> {
        let path = components(namespace)?;
        let entries = self.folder(&self.list(commit)?, &path)?;
        let mut side = Side::new();
        let mut files = Vec::new();
        for entry in entries {
            let Some((id, exact)) = memory_stem(&entry.name) else {
                continue;
            };
            if !exact {
                // As the store reads it: the memory is not deleted. A plain
                // `<id>.md` beside it, listed later or not, still wins.
                side.entry(id.to_string()).or_insert(Found::Unreadable);
            } else if entry.is_plain_file() {
                files.push((id.to_string(), entry.id));
            } else {
                side.insert(id.to_string(), Found::Unreadable);
            }
        }
        let ids: Vec<String> = files.iter().map(|(_, object)| object.clone()).collect();
        for ((id, _), bytes) in files.into_iter().zip(self.blobs(&ids)?) {
            side.insert(id, Found::File(bytes));
        }
        Ok(side)
    }

    fn commit(
        &self,
        parent: Option<&str>,
        namespace: &str,
        changes: &[Change],
        marker: Option<(&str, &[u8])>,
        message: &str,
    ) -> Result<String, GitError> {
        let path = components(namespace)?;
        let mut edits = Vec::with_capacity(changes.len());
        for change in changes {
            if change.id.contains(['/', '\0']) {
                return Err(GitError::Other(format!("not a file name: {}", change.id)));
            }
            let blob = match &change.then {
                Some(bytes) => Some(self.write_blob(bytes)?),
                None => None,
            };
            edits.push((format!("{}.md", change.id).into_bytes(), blob));
        }
        let mut root = match parent {
            Some(parent) => self.list(parent)?,
            None => Vec::new(),
        };
        if !edits.is_empty() {
            // Beside `<id>.MD`, an `<id>.md` would be a second file of one
            // memory, and one file of the two on a system that ignores case.
            let folder = self.folder(&root, &path)?;
            for (name, _) in &edits {
                let taken = |entry: &Entry| {
                    matches!(memory_stem(&entry.name), Some((id, false))
                        if memory_stem(name).is_some_and(|(wanted, _)| wanted == id))
                };
                if !folder.iter().any(|entry| entry.name == *name) && folder.iter().any(taken) {
                    return Err(GitError::Other(format!(
                        "the repository has `{}` under another spelling of `.md`",
                        String::from_utf8_lossy(name)
                    )));
                }
            }
            root = self.edit(root, &path, &edits)?;
        }
        if let Some((name, bytes)) = marker {
            let edit = (name.as_bytes().to_vec(), Some(self.write_blob(bytes)?));
            root = self.edit(root, &[], &[edit])?;
        }
        let tree = self.write_tree(&root)?;

        let mut command = self.git();
        command.args(["commit-tree", "--no-gpg-sign", &tree]);
        if let Some(parent) = parent {
            command.args(["-p", parent]);
        }
        command.args(["-F", "-"]);
        // Without a date of banto's, a commit says which time zone its machine
        // is in.
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let date = format!("@{now} +0000");
        command
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date);
        let output = self
            .runner
            .run(command, Some(message.as_bytes().to_vec()), false)?
            .success()?;
        Ok(output.line())
    }

    fn push(&self, parent: Option<&str>, commit: &str) -> Result<Pushed, GitError> {
        if !is_object_id(commit) {
            return Err(GitError::Other(format!("not an object id: {commit}")));
        }
        // A plain push takes any fast-forward, also from a branch that was taken
        // back to an older commit or deleted (to get a secret out of history,
        // say), and would put it all back. `--force-with-lease` would compare
        // and swap in one step, and is not used: nothing here is ever forced. So
        // a branch taken back between this look and the push is restored.
        if self.remote_head()?.as_deref() != parent {
            return Ok(Pushed::Behind);
        }
        // A URL given to `git push` itself is rewritten by the operator's
        // `url.<base>.pushInsteadOf`, which `ls-remote` and `fetch` do not read:
        // the memories would go where the marker was not looked for. A remote
        // with an explicit `pushurl` is left alone by it, and `insteadOf` still
        // applies to all three alike.
        let pattern = format!("^remote\\.{PUSH_REMOTE}\\.");
        let theirs = self.local(&["config", "--name-only", "--get-regexp", &pattern], None)?;
        match theirs.status.code() {
            Some(1) => {}
            // Their URLs would be pushed to as well as this one.
            Some(0) => {
                return Err(GitError::Other(format!(
                    "your Git configuration has `remote.{PUSH_REMOTE}.*`, a name banto needs: \
                     rename that remote"
                )));
            }
            _ => return Err(GitError::Other(theirs.words())),
        }
        let refspec = format!("{commit}:{BRANCH_REF}");
        let mut command = self.remote()?;
        for key in ["url", "pushurl"] {
            command.args(["-c", &format!("remote.{PUSH_REMOTE}.{key}={}", self.url)]);
        }
        command.args([
            "push",
            "--porcelain",
            "--no-verify",
            "--no-signed",
            "--no-follow-tags",
            "--recurse-submodules=no",
            "--",
            PUSH_REMOTE,
            &refspec,
        ]);
        let output = match self.runner.run(command, None, true) {
            Ok(output) => output,
            // The server may have taken it before the answer was given up on.
            Err(GitError::TimedOut(words)) => {
                return match self.remote_head() {
                    Ok(now) if now.as_deref() == Some(commit) => Ok(Pushed::Done),
                    // Another's commit may stand on ours.
                    Ok(now) if now.as_deref() != parent => Err(GitError::MaybeSent(words)),
                    _ => Err(GitError::TimedOut(words)),
                };
            }
            Err(error) => return Err(error),
        };
        if output.status.success() {
            return Ok(Pushed::Done);
        }
        let rejected = String::from_utf8_lossy(&output.stdout)
            .lines()
            .find(|line| line.starts_with('!'))
            .map(|line| scrub(&line.replace('\t', " ")));
        // Where the branch is now says why, whatever words the server used.
        let now = self.remote_head()?;
        if now.as_deref() == Some(commit) {
            Ok(Pushed::Done)
        } else if now.as_deref() != parent {
            // Only a refusal says that ours is not under what is there now. A
            // lost connection is a `!` line too (`[remote failure]`).
            if rejected.is_some_and(|line| {
                line.contains("[rejected]") || line.contains("[remote rejected]")
            }) {
                Ok(Pushed::Behind)
            } else {
                Err(GitError::MaybeSent(output.words()))
            }
        } else {
            match rejected {
                Some(line) => Err(GitError::Other(format!("{line}\n{}", output.words()))),
                None => Err(GitError::Unreachable(output.words())),
            }
        }
    }
}

/// `remote.origin.url` of the repository `dir` is in, as written there: without
/// `insteadOf`, which may differ from machine to machine. `None` when `dir` is
/// in no repository or it has no origin.
pub fn read_origin_url(dir: &Path) -> Result<Option<String>, GitError> {
    origin_url_with(&Runner::new(false), dir)
}

fn origin_url_with(runner: &Runner, dir: &Path) -> Result<Option<String>, GitError> {
    let mut command = runner.command();
    command.arg("-C").arg(dir).args(["rev-parse", "--git-dir"]);
    let output = runner.run(command, None, false)?;
    if !output.status.success() {
        return if output.stderr.contains("not a git repository") {
            Ok(None)
        } else {
            Err(GitError::Other(output.words()))
        };
    }
    let mut command = runner.command();
    command.arg("-C").arg(dir).args([
        "config",
        "--local",
        "--includes",
        "-z",
        "--get-all",
        "remote.origin.url",
    ]);
    let output = runner.run(command, None, false)?;
    match output.status.code() {
        // The first of several is the one git fetches from.
        Some(0) => Ok(output
            .stdout
            .split(|byte| *byte == 0)
            .next()
            .filter(|url| !url.is_empty())
            .map(|url| String::from_utf8_lossy(url).into_owned())),
        Some(1) => Ok(None),
        _ => Err(GitError::Other(output.words())),
    }
}

/// The settings of the operator's that would change what is stored or sent.
/// Given on the command line, they win over every configuration file.
fn overrides(command: &mut Command, clone: Option<&Path>) {
    for setting in [
        "core.autocrlf=false",
        "core.safecrlf=false",
        "core.precomposeUnicode=false",
        "core.logAllRefUpdates=false",
        "i18n.commitEncoding=utf-8",
        "gc.auto=0",
        "maintenance.auto=false",
        "fetch.writeCommitGraph=false",
        "fetch.recurseSubmodules=false",
        // An empty value clears the list set elsewhere.
        "push.pushOption=",
        // Else an address is made up from the login and host names.
        "user.useConfigOnly=true",
    ] {
        command.args(["-c", setting]);
    }
    if let Some(clone) = clone {
        // A folder that is never made: no hook of the operator's runs.
        let mut hooks = OsString::from("core.hooksPath=");
        hooks.push(clone.join("no-hooks"));
        command.arg("-c").arg(hooks);
    }
}

/// Whether a variable of the caller's reaches `git`. Of `GIT_*`, only what says
/// how to connect, where the configuration is and who commits, as for any
/// commit of theirs: the rest can point `git` at another repository or index,
/// or date a commit in their time zone.
fn keeps_variable(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return true;
    };
    // Windows keeps each drive's current folder under names like `=C:`.
    if name.is_empty() || name.starts_with('=') {
        return false;
    }
    let name = if cfg!(windows) {
        name.to_ascii_uppercase()
    } else {
        name.to_string()
    };
    if !name.starts_with("GIT_") {
        return true;
    }
    const KEPT: [&str; 12] = [
        "GIT_SSH",
        "GIT_SSH_COMMAND",
        "GIT_SSH_VARIANT",
        "GIT_ASKPASS",
        "GIT_EXEC_PATH",
        "GIT_CONFIG_GLOBAL",
        "GIT_CONFIG_SYSTEM",
        "GIT_CONFIG_NOSYSTEM",
        "GIT_AUTHOR_NAME",
        "GIT_AUTHOR_EMAIL",
        "GIT_COMMITTER_NAME",
        "GIT_COMMITTER_EMAIL",
    ];
    const PREFIXES: [&str; 6] = [
        "GIT_SSL_",
        "GIT_PROXY_",
        "GIT_HTTP_",
        "GIT_CONFIG_KEY_",
        "GIT_CONFIG_VALUE_",
        "GIT_CONFIG_COUNT",
    ];
    KEPT.contains(&name.as_str()) || PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

fn same_variable_name(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

/// With nobody to answer, a session of its own has no controlling terminal, so
/// `ssh` cannot open one to ask; it is also a process group, to stop as a whole.
#[cfg(unix)]
fn detach(command: &mut Command, interactive: bool) {
    use std::os::unix::process::CommandExt;
    if interactive {
        return;
    }
    // SAFETY: `setsid` is async-signal-safe and nothing else runs between fork
    // and exec.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// With nobody to answer, a console that nobody sees. A prompt read from it
/// ends with the time limit.
#[cfg(windows)]
fn detach(command: &mut Command, interactive: bool) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    if !interactive {
        command.creation_flags(CREATE_NO_WINDOW);
    }
}

/// Stops `git` and what it started (`ssh`, a credential helper), which would
/// otherwise go on waiting. Only used on a child given [`detach`].
#[cfg(unix)]
fn stop(child: &mut Child) {
    if let Ok(group) = libc::pid_t::try_from(child.id()) {
        // SAFETY: the child leads its own group and has not been reaped, so the
        // number cannot be another's.
        unsafe {
            libc::killpg(group, libc::SIGKILL);
        }
    }
    let _ = child.kill();
}

#[cfg(windows)]
fn stop(child: &mut Child) {
    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &child.id().to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
}

/// The id an entry of a folder is named for, and whether its extension is
/// spelled `.md`; `None` for a name with no such extension in any case.
fn memory_stem(name: &[u8]) -> Option<(&str, bool)> {
    let name = std::str::from_utf8(name).ok()?;
    let at = name.len().checked_sub(3)?;
    let extension = name.get(at..)?;
    extension
        .eq_ignore_ascii_case(".md")
        .then(|| (&name[..at], extension == ".md"))
}

/// The exit status, or `None` once `limit` is over and the child is stopped.
fn wait(child: &mut Child, limit: Option<Duration>) -> Result<Option<ExitStatus>, GitError> {
    let failed = |error: io::Error| GitError::Other(format!("waiting for `git`: {error}"));
    let Some(limit) = limit else {
        return child.wait().map(Some).map_err(failed);
    };
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(failed)? {
            return Ok(Some(status));
        }
        if started.elapsed() >= limit {
            stop(child);
            let _ = child.wait();
            return Ok(None);
        }
        thread::sleep(Duration::from_millis(10));
    }
}

/// Reads a pipe on its own thread, a piece at a time.
fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> mpsc::Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    if let Some(mut pipe) = pipe {
        thread::spawn(move || {
            let mut buffer = [0u8; 8192];
            loop {
                match pipe.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(read) => {
                        if sender.send(buffer[..read].to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        });
    }
    receiver
}

/// What a pipe gave, and whether it ended within `grace`.
fn collect(pipe: &mpsc::Receiver<Vec<u8>>, grace: Duration) -> (Vec<u8>, bool) {
    let deadline = Instant::now() + grace;
    let mut bytes = Vec::new();
    loop {
        match pipe.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(piece) => bytes.extend(piece),
            Err(mpsc::RecvTimeoutError::Disconnected) => return (bytes, true),
            Err(mpsc::RecvTimeoutError::Timeout) => return (bytes, false),
        }
    }
}

/// `text` without the user information of any URL in it that may hold a secret:
/// one with a password, or any over HTTP, where a token is often the user name.
fn scrub(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (before, after) = rest.split_at(at + 3);
        out.push_str(before);
        let end = after
            .find(|c: char| c == '/' || c.is_whitespace() || c == '\'' || c == '"')
            .unwrap_or(after.len());
        let authority = &after[..end];
        let scheme = &before[..before.len() - 3];
        let web = scheme.to_ascii_lowercase().ends_with("http")
            || scheme.to_ascii_lowercase().ends_with("https");
        match authority.rsplit_once('@') {
            Some((user, host)) if web || user.contains(':') => out.push_str(host),
            _ => out.push_str(authority),
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

fn is_object_id(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn components(namespace: &str) -> Result<Vec<&str>, GitError> {
    let path: Vec<&str> = namespace.split('/').collect();
    if path
        .iter()
        .any(|part| part.is_empty() || *part == "." || *part == ".." || part.contains('\0'))
    {
        return Err(GitError::Other(format!("not a folder name: {namespace}")));
    }
    Ok(path)
}

/// One line of a tree. The name is bytes: a foreign entry's need not be UTF-8.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    mode: String,
    kind: String,
    id: String,
    name: Vec<u8>,
}

impl Entry {
    fn file(name: Vec<u8>, id: String) -> Self {
        Entry {
            mode: "100644".to_string(),
            kind: "blob".to_string(),
            id,
            name,
        }
    }

    fn is_plain_file(&self) -> bool {
        self.mode == "100644" || self.mode == "100755"
    }

    /// `<mode> <type> <id>\t<name>`, as `ls-tree -z` writes it.
    fn parse(record: &[u8]) -> Result<Entry, GitError> {
        let broken = || GitError::Other("unexpected output from `git ls-tree`".to_string());
        let tab = record.iter().position(|b| *b == b'\t').ok_or_else(broken)?;
        let head = std::str::from_utf8(&record[..tab]).map_err(|_| broken())?;
        let mut words = head.split(' ');
        let mut word = || words.next().map(str::to_string).ok_or_else(broken);
        Ok(Entry {
            mode: word()?,
            kind: word()?,
            id: word()?,
            name: record[tab + 1..].to_vec(),
        })
    }
}

#[cfg(test)]
mod tests;
