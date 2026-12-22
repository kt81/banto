//! `banto memory sync [--yes <code>]`: one project's shared memory, brought in
//! line with its folder in a Git repository, after a person has seen the list of
//! what that changes.
//!
//! The rules are `banto_core::memory::sync`, the repository and the store are
//! `banto_io::memory`; this is the order they are called in and how a call ends.
//! The order is cut in three so that a later automatic sync can skip the middle:
//! [`prepare`] reads and decides, [`ask`] shows the list and takes the answer,
//! [`carry_out`] sends, applies and records.
//!
//! The sync lock is held while `git` runs and while the store is written, and
//! let go while a person reads the list: a second sync would otherwise fail for
//! as long as one prompt stays open. That is safe because a `y` is taken as a
//! `--yes` with the code of the list that was shown: everything is read again
//! under the lock, and nothing is carried out unless the code comes out the
//! same. The project's own lock, which a session's `memory_save` waits for, is
//! only ever taken inside `ProjectMemory`, never around a `git` call.

use std::collections::BTreeSet;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use banto_core::memory::report;
use banto_core::memory::sync::decide::{Decision, ItemKind, Reason, decide};
use banto_core::memory::sync::text::{
    Listing, ask_through_the_agent, confirmation_code, list_text, shown_title, stale_code,
};
use banto_core::memory::sync::{Change, Revisions, Side, base, marker, namespace, secrets};
use banto_io::data_dir::DataDir;
use banto_io::memory::{
    GitError, ProjectMemory, ProjectResolution, Pushed, StoreError, SyncRepository, SyncState,
    record_remote_namespace, remote_namespace, resolve_or_register_project,
};

use crate::ledger_cli::EXIT_UNREADABLE;
use crate::memory_cli::EXIT_FAILED;

/// The person at the terminal answered something other than `y`.
pub(crate) const EXIT_DECLINED: i32 = 3;
/// A list was printed, nothing was changed, and its code is waited for. A number
/// of its own, so that a caller that reads only the status cannot take it for a
/// sync that happened.
pub(crate) const EXIT_WAITING: i32 = 6;

const COMMAND: &str = "banto memory sync";

/// What one call was asked to do, and what it may use.
pub(crate) struct Call<'a> {
    pub data_dir: Option<&'a DataDir>,
    pub cwd: &'a Path,
    /// `[memory] sync_repository`.
    pub repository: Option<&'a str>,
    /// Stdin and stdout are both a terminal: a person can be asked.
    pub interactive: bool,
    /// The `--yes` code.
    pub yes: Option<&'a str>,
    /// `banto` with the global options this call was given, so that the next
    /// command the output names looks at the same data and config.
    pub command_line: &'a str,
}

/// The programs outside banto, so that a test can stand in for them.
pub(crate) struct Outside<'a> {
    /// The repository at the URL, cloned at the path.
    pub repository: &'a dyn Fn(PathBuf, &str) -> Box<dyn SyncRepository>,
    /// `remote.origin.url` of the repository a directory is in.
    pub origin: &'a dyn Fn(&Path) -> Result<Option<String>, GitError>,
}

/// The person's side of a call.
pub(crate) struct Terminal<'a> {
    pub input: &'a mut dyn BufRead,
    pub out: &'a mut dyn Write,
    /// Drops what was typed and not yet read, before a question.
    pub discard_typed: &'a mut dyn FnMut(),
}

/// How a call ended: what to say on standard error, if anything, and the status.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct End {
    pub code: i32,
    pub message: Option<String>,
}

impl End {
    fn done(code: i32) -> Self {
        Self {
            code,
            message: None,
        }
    }

    fn failed(message: impl std::fmt::Display) -> Self {
        Self {
            code: EXIT_FAILED,
            message: Some(format!("{COMMAND}: {message}")),
        }
    }
}

/// Which project, folder and repository a call is about.
struct Target<'a> {
    data_dir: &'a DataDir,
    memory: ProjectMemory,
    project_id: String,
    url: &'a str,
    /// The URL as it may be shown and kept: no password.
    shown_url: String,
    namespace: String,
    /// This command as this call was started, for the messages that ask to run
    /// it again.
    command: String,
}

/// What a sync would do, as things stood when it was read.
struct Prepared {
    repository: Box<dyn SyncRepository>,
    head: Option<String>,
    /// The base the decision was made from.
    base: Revisions,
    decision: Decision,
    text: String,
    code: String,
}

impl Prepared {
    fn changes_nothing(&self) -> bool {
        self.decision.local.is_empty() && self.decision.remote.is_empty()
    }

    /// The status of a call that did all it could.
    fn status(&self) -> i32 {
        let unreadable = self.decision.items.iter().any(|item| {
            matches!(
                item.kind,
                ItemKind::LeftAlone(Reason::UnreadableHere | Reason::UnreadableThere)
            )
        });
        if unreadable { EXIT_UNREADABLE } else { 0 }
    }
}

/// What [`carry_out`] came to.
enum Outcome {
    /// Someone else sent first: nothing was changed on either side.
    Behind,
    Ended(End),
}

pub(crate) fn run(call: &Call, outside: &Outside, terminal: &mut Terminal) -> End {
    match sync(call, outside, terminal) {
        Ok(end) | Err(end) => end,
    }
}

fn sync(call: &Call, outside: &Outside, terminal: &mut Terminal) -> Result<End, End> {
    let target = target(call, outside)?;
    let prepared = {
        let state = lock(target.data_dir)?;
        let prepared = prepare(&target, outside, &state)?;
        if prepared.changes_nothing() {
            return Ok(nothing_to_do(&target, &prepared, terminal.out));
        }
        if call.yes == Some(prepared.code.as_str()) {
            return match carry_out(&target, &state, prepared, terminal.out)? {
                Outcome::Ended(end) => Ok(end),
                Outcome::Behind => {
                    let again = prepare(&target, outside, &state)?;
                    say(
                        terminal.out,
                        "Someone else sent to the repository first. Nothing was changed.\n",
                    )?;
                    show_and_stop(call, &target, &again, terminal.out)
                }
            };
        }
        prepared
    };
    if call.interactive && call.yes.is_none() {
        return ask(&target, outside, prepared, terminal);
    }
    if let Some(given) = call.yes {
        say(terminal.out, &format!("{}\n", stale_code(given)))?;
    }
    show_and_stop(call, &target, &prepared, terminal.out)
}

/// The project and its folder. Registers the project; reads nothing of the
/// repository.
fn target<'a>(call: &Call<'a>, outside: &Outside) -> Result<Target<'a>, End> {
    let Some(url) = call.repository else {
        return Err(End::failed(
            "no repository to sync with. Add one, which should be private, to banto's \
             config.toml:\n\n  [memory]\n  sync_repository = \"<Git URL>\"\n\nNothing was \
             contacted and nothing was changed.",
        ));
    };
    let Some(data_dir) = call.data_dir else {
        return Err(End::failed(
            "banto has no data directory here, so there is no shared memory",
        ));
    };
    let project_id = match resolve_or_register_project(data_dir, call.cwd) {
        ProjectResolution::Resolved { project_id, root } => (project_id, root),
        ProjectResolution::Excluded(why) => {
            return Err(End {
                code: EXIT_FAILED,
                message: Some(report::refuse_excluded(COMMAND, why)),
            });
        }
        ProjectResolution::NotADirectory => {
            return Err(End {
                code: EXIT_FAILED,
                message: Some(report::refuse_not_a_directory(COMMAND)),
            });
        }
        ProjectResolution::Failed(error) => return Err(End::failed(error)),
    };
    let (project_id, root) = project_id;
    let namespace = folder(data_dir, &project_id, Path::new(&root), outside)?;
    let memory = ProjectMemory::open(data_dir, &project_id).map_err(End::failed)?;
    Ok(Target {
        data_dir,
        memory,
        project_id,
        url,
        shown_url: namespace::display_url(url),
        namespace,
        command: format!("{} memory sync", call.command_line),
    })
}

/// The project's folder in the repository: the one `projects.toml` names, else
/// the one its origin makes.
fn folder(
    data_dir: &DataDir,
    project_id: &str,
    root: &Path,
    outside: &Outside,
) -> Result<String, End> {
    let by_hand = format!(
        "Name one in {}, in the table [projects.{project_id}]:\n\n  remote_namespace = \
         \"host/owner/name\"\n\nand use the same name on every machine.",
        data_dir.project_index_path().display()
    );
    if let Some(named) = remote_namespace(data_dir, project_id).map_err(End::failed)? {
        return match namespace::validate(&named) {
            Ok(()) => Ok(named),
            Err(why) => Err(End::failed(format!(
                "the remote_namespace in projects.toml cannot be a folder name: {why}\n{by_hand}"
            ))),
        };
    }
    let origin = (outside.origin)(root).map_err(End::failed)?;
    origin
        .as_deref()
        .and_then(namespace::from_origin)
        .ok_or_else(|| {
            let what = match origin {
                Some(_) => "its origin does not make a folder name",
                None => "this project has no origin",
            };
            End::failed(format!(
                "there is no folder name for this project: {what}. {by_hand}"
            ))
        })
}

fn lock(data_dir: &DataDir) -> Result<SyncState, End> {
    SyncState::lock(data_dir).map_err(|error| match error {
        StoreError::LockTimeout(_) => {
            End::failed("another `banto memory sync` is running. Run this again when it is done.")
        }
        error => End::failed(error),
    })
}

/// Fetches, reads both sides and the base, and decides. Writes only the base,
/// and only what is true without any change being made: what both sides already
/// hold alike, and what neither holds any more.
fn prepare(target: &Target, outside: &Outside, state: &SyncState) -> Result<Prepared, End> {
    let clone = state.repository_path(target.url).map_err(End::failed)?;
    let repository = (outside.repository)(clone, target.url);
    let head = repository.fetch().map_err(End::failed)?;
    let remote = match &head {
        Some(head) => {
            check_marker(target, repository.as_ref(), head)?;
            repository
                .read_folder(head, &target.namespace)
                .map_err(End::failed)?
        }
        None => Side::new(),
    };
    let local = target.memory.read_side().map_err(End::failed)?;
    let base = read_base(target, repository.as_ref(), head.as_deref(), state)?;
    let decision = decide(&local, &remote, &base, &secrets::find);
    // Before the list and before any record: what is sent is a commit of the
    // user's. Receiving alone makes none.
    if !decision.remote.is_empty() {
        repository
            .identity()
            .map_err(|error| no_identity(target, error))?;
    }

    if let Some(head) = &head {
        let not_yet: BTreeSet<String> = ids(&decision.local).chain(ids(&decision.remote)).collect();
        write_base(
            target,
            state,
            head,
            decision.base_to_record(&base, &not_yet),
        )
        .map_err(End::failed)?;
    }

    let listing = Listing {
        repository: target.url,
        namespace: &target.namespace,
        remote_count: remote.len(),
        // An empty repository with nothing to send gets no marker.
        write_marker: head.is_none() && !decision.remote.is_empty(),
        decision: &decision,
    };
    let text = list_text(&listing, target.memory.dir());
    let code = confirmation_code(&listing);
    Ok(Prepared {
        repository,
        head,
        base,
        decision,
        text,
        code,
    })
}

fn no_identity(target: &Target, error: GitError) -> End {
    let GitError::NoIdentity(words) = error else {
        return End::failed(error);
    };
    let command = &target.command;
    End::failed(format!(
        "Git has no name and address to put on a commit, so nothing was sent or changed. Set \
         them, then run `{command}` again:\n\n  git config --global user.name \"Your Name\"\n  \
         git config --global user.email \"you@example.com\"\n\nGit said: {}",
        words.lines().last().unwrap_or_default()
    ))
}

/// A repository with anything in it has to say it is banto's: a mistyped URL
/// must not receive memories.
fn check_marker(target: &Target, repository: &dyn SyncRepository, head: &str) -> Result<(), End> {
    let bytes = repository
        .root_file(head, marker::FILE_NAME)
        .map_err(End::failed)?;
    let url = &target.shown_url;
    match bytes.map(|bytes| marker::read(&bytes)) {
        Some(marker::Marker::Ours) => Ok(()),
        Some(marker::Marker::Newer(format)) => Err(End::failed(format!(
            "{url} is in format {format}, which this banto does not know. Update banto. \
             Nothing was changed."
        ))),
        Some(marker::Marker::NotOurs) | None => Err(End::failed(format!(
            "{url} is neither empty nor a repository of banto's shared memories (it has no \
             {} that says so). Check sync_repository; use an empty repository to start one. \
             Nothing was sent or changed.",
            marker::FILE_NAME
        ))),
    }
}

/// The stored base, if it is of this repository and folder and was seen at a
/// commit the repository still has in its history; else none, which removes
/// nothing.
fn read_base(
    target: &Target,
    repository: &dyn SyncRepository,
    head: Option<&str>,
    state: &SyncState,
) -> Result<Revisions, End> {
    let Some(head) = head else {
        return Ok(Revisions::new());
    };
    let record = state
        .read_base(&target.project_id)
        .map_err(End::failed)?
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|text| base::parse(&text, &target.shown_url, &target.namespace));
    Ok(match record {
        Some(record)
            if repository
                .contains(head, &record.commit)
                .map_err(End::failed)? =>
        {
            record.revisions
        }
        _ => Revisions::new(),
    })
}

fn write_base(
    target: &Target,
    state: &SyncState,
    commit: &str,
    revisions: Revisions,
) -> Result<(), StoreError> {
    let record = base::BaseRecord {
        repository: target.shown_url.clone(),
        namespace: target.namespace.clone(),
        commit: commit.to_string(),
        revisions,
    };
    state.write_base(&target.project_id, base::format(&record).as_bytes())
}

fn ids(changes: &[Change]) -> impl Iterator<Item = String> + '_ {
    changes.iter().map(|change| change.id.clone())
}

/// Ends a call whose list has no change in it: the list says so, and says
/// what was left alone.
fn nothing_to_do(target: &Target, prepared: &Prepared, out: &mut dyn Write) -> End {
    if let Err(end) = say(out, &prepared.text) {
        return end;
    }
    match remember_folder(target) {
        Ok(()) => End::done(prepared.status()),
        Err(end) => end,
    }
}

/// Keeps the folder's name once a sync has finished, so that a changed origin
/// does not move the project to another folder.
fn remember_folder(target: &Target) -> Result<(), End> {
    record_remote_namespace(target.data_dir, &target.project_id, &target.namespace)
        .map(|_| ())
        .map_err(|error| {
            End::failed(format!(
                "synced, but the folder name could not be recorded in projects.toml: {error}"
            ))
        })
}

/// Prints the list and how to carry it out, for a caller that cannot be asked.
fn show_and_stop(
    call: &Call,
    target: &Target,
    prepared: &Prepared,
    out: &mut dyn Write,
) -> Result<End, End> {
    if prepared.changes_nothing() {
        return Ok(nothing_to_do(target, prepared, out));
    }
    let next = ask_through_the_agent(&prepared.code, call.command_line);
    say(out, &format!("{}\n{next}", prepared.text))?;
    Ok(End::done(EXIT_WAITING))
}

/// Shows the list, asks, and carries out what was agreed to. Asks again for as
/// long as the list has changed by the time of the `y`.
fn ask(
    target: &Target,
    outside: &Outside,
    mut shown: Prepared,
    terminal: &mut Terminal,
) -> Result<End, End> {
    loop {
        say(terminal.out, &format!("{}\n", shown.text))?;
        // After the list and before the question, so that only an answer to
        // the question is read.
        (terminal.discard_typed)();
        say(terminal.out, "Send, receive and remove as listed? [y/N] ")?;
        let mut answer = String::new();
        terminal
            .input
            .read_line(&mut answer)
            .map_err(|error| End::failed(format!("could not read the answer: {error}")))?;
        // An answer ended by end of input leaves the cursor on the question.
        if !answer.ends_with('\n') {
            say(terminal.out, "\n")?;
        }
        if !matches!(answer.trim(), "y" | "Y") {
            say(terminal.out, "Nothing was sent or changed.\n")?;
            return Ok(End::done(EXIT_DECLINED));
        }
        let state = lock(target.data_dir)?;
        let now = prepare(target, outside, &state)?;
        if now.changes_nothing() {
            return Ok(nothing_to_do(target, &now, terminal.out));
        }
        shown = if now.code == shown.code {
            match carry_out(target, &state, now, terminal.out)? {
                Outcome::Ended(end) => return Ok(end),
                Outcome::Behind => prepare(target, outside, &state)?,
            }
        } else {
            now
        };
        if shown.changes_nothing() {
            return Ok(nothing_to_do(target, &shown, terminal.out));
        }
        say(
            terminal.out,
            "\nThe list changed while you were reading it. Nothing was changed. It is now:\n\n",
        )?;
    }
}

#[cfg(test)]
thread_local! {
    /// Stands for a process killed between the push and the changes here.
    static STOP_BEFORE_APPLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Commits and pushes what goes to the repository, then makes the changes here,
/// then records the base. Asks nothing: the caller has the person's agreement,
/// or a later automatic sync has its own.
fn carry_out(
    target: &Target,
    state: &SyncState,
    prepared: Prepared,
    out: &mut dyn Write,
) -> Result<Outcome, End> {
    let Prepared {
        repository,
        head,
        base,
        decision,
        ..
    } = &prepared;
    let command = &target.command;

    let mut commit = head.clone();
    if !decision.remote.is_empty() {
        let marker_text = marker::text();
        let marker = head
            .is_none()
            .then_some((marker::FILE_NAME, marker_text.as_bytes()));
        let made = repository
            .commit(
                head.as_deref(),
                &target.namespace,
                &decision.remote,
                marker,
                &format!("banto memory sync: {}", target.namespace),
            )
            .map_err(End::failed)?;
        let pushed = repository.push(head.as_deref(), &made).map_err(|error| {
            let failed = match error {
                GitError::MaybeSent(_) => String::new(),
                _ => "could not send: ".to_string(),
            };
            End::failed(format!(
                "{failed}{error}\nNothing on this machine was changed. Run `{command}` again: \
                 its list shows what the repository has."
            ))
        })?;
        if pushed == Pushed::Behind {
            return Ok(Outcome::Behind);
        }
        // Recorded before anything is applied here: a run stopped from now on
        // must not send again what another machine has since deleted or
        // changed. A failure shows in the record made after applying.
        let none_applied = ids(&decision.local).collect();
        let _ = write_base(
            target,
            state,
            &made,
            decision.base_to_record(base, &none_applied),
        );
        commit = Some(made);
    }
    let sent = decision.remote.len();
    #[cfg(test)]
    if STOP_BEFORE_APPLY.get() {
        panic!("stopped before applying");
    }

    let (not_made, failure) = match target.memory.apply(&decision.local) {
        Ok(applied) => (applied.skipped.into_iter().collect::<BTreeSet<_>>(), None),
        Err(error) => {
            let done: BTreeSet<String> = error.applied.done.into_iter().collect();
            let not_made = ids(&decision.local)
                .filter(|id| !done.contains(id))
                .collect();
            (not_made, Some(error.source))
        }
    };
    // A change that was not made keeps its old entry, so that the next sync
    // sees both sides' text and loses neither.
    let recorded = match &commit {
        Some(commit) => write_base(
            target,
            state,
            commit,
            decision.base_to_record(base, &not_made),
        ),
        None => Ok(()),
    };

    let named = || {
        not_made
            .iter()
            .map(|id| {
                let title = decision
                    .items
                    .iter()
                    .find(|item| item.id == *id)
                    .and_then(|item| item.title.as_deref());
                match title {
                    Some(title) => format!("\n  {} ({id})", shown_title(title)),
                    None => format!("\n  {id}"),
                }
            })
            .collect::<String>()
    };
    let mut counted = Vec::new();
    if sent > 0 {
        counted.push(format!("Sent to the repository: {sent} change(s)."));
    }
    if !decision.local.is_empty() {
        counted.push(format!(
            "Applied here: {here} of {all}.",
            here = decision.local.len() - not_made.len(),
            all = decision.local.len(),
        ));
    }
    let so_far = counted.join(" ");
    if let Some(error) = failure {
        return Ok(Outcome::Ended(End::failed(format!(
            "{error}\n{so_far} Not yet applied here:{}\nRun `{command}` again to finish.",
            named()
        ))));
    }
    if let Err(error) = recorded {
        return Ok(Outcome::Ended(End::failed(format!(
            "{error}\n{so_far} What was synced could not be recorded. Run `{command}` again \
             to finish."
        ))));
    }
    if !not_made.is_empty() {
        return Ok(Outcome::Ended(End::failed(format!(
            "these changed here after the list was made and were left as they are:{}\n{so_far} \
             Run `{command}` again to finish.",
            named()
        ))));
    }
    say(out, &format!("Synced. {so_far}\n"))?;
    remember_folder(target)?;
    Ok(Outcome::Ended(End::done(prepared.status())))
}

fn say(out: &mut dyn Write, text: &str) -> Result<(), End> {
    out.write_all(text.as_bytes())
        .and_then(|()| out.flush())
        .map_err(|error| End::failed(format!("failed to write the answer: {error}")))
}

#[cfg(test)]
mod tests;
