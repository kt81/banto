//! The text of `banto --help` and of the help of `list`, `archive`, `unarchive` and
//! `memory`.
//!
//! There is no separate manual: an agent that has never seen banto, and an operator
//! at a PowerShell prompt, finish a job from these pages. Keep them ASCII (a Windows
//! console that is not UTF-8 garbles anything else) and every line within 100
//! columns; clap is built without `wrap_help`, so it never wraps a line for us.
//! `tests/help.rs` renders each page through the binary and checks both, and
//! collects the keys the commands print from the real structs.
//!
//! Each page is complete for its own command, and the top page is complete for the
//! one job its example does, so an agent that finishes that job opens no other page.
//! `-h` is the short page and ends with where `--help` is. The chunks that two pages
//! share ([`DATABASE`], [`UI_TIMING`], [`refused_line`]) are written once and
//! combined per page; `archive` and `unarchive` are one function of [`Direction`] so
//! they cannot drift apart.
//!
//! A word the reader may not know (brigade, Director, Worker, Goinkyo, Planner) is
//! explained where it first appears on a page, not in a glossary.

use crate::archive_cli::Direction;
use crate::ledger_cli::{EXIT_REFUSED, EXIT_UNLISTED, EXIT_UNREADABLE};
use crate::memory_cli::{EXIT_FAILED, EXIT_USAGE};
use crate::memory_sync::{EXIT_DECLINED, EXIT_WAITING};

/// The first line of every page that starts with what banto is.
pub(crate) const ABOUT: &str = "Resident TUI that lists Claude Code and Codex sessions and resumes them in panes it hosts itself";

/// `banto --help` and `banto -h`, after the options: one job done start to finish, with
/// the filter written out in the shell of the OS this binary was built for, and where the
/// other pages are. The pipeline carries the three steps itself (read, narrow, pass on),
/// so no numbered list is needed.
///
/// The root command has no `long_about` and no `after_long_help` on purpose. With one,
/// clap lays `--help` out with a blank line after every option, which takes this page
/// past the 40 lines it is held to; without, `-h` and `--help` are the same page.
///
/// Both examples are compiled on every OS and [`cfg!`] picks one at run time: a constant
/// gated by `cfg(windows)` would be dead code on the other OS, and only that OS's
/// `clippy -D warnings` would say so (AGENTS.md, invariant 5). It also lets the tests
/// of each OS read the other one.
pub(crate) fn top() -> String {
    top_for(cfg!(windows))
}

/// [`top`] for either OS, whatever this binary was built for.
fn top_for(windows: bool) -> String {
    let example = if windows {
        EXAMPLE_POWERSHELL
    } else {
        EXAMPLE_BASH
    };
    format!("{TOP_BEFORE}{example}{TOP_AFTER}")
}

const TOP_BEFORE: &str =
    "Without a command it opens the UI. `list`, `archive` and `unarchive` read and change the
same session list; `banto memory import` says how to move older memory in.
Example: archive the sessions idle for long, not pinned, not a brigade's Director (a brigade is
a team of agent sessions banto runs; its Director is the one you talk to). Take ids from
`banto list --json`, never from plain `banto list`.

";

const EXAMPLE_BASH: &str = r#"  bash with jq:
    banto list --json |
      jq -r '.sessions[] | select(.activity == "older" and (.pinned|not) and .role == null).id' |
      banto archive -
"#;

const EXAMPLE_POWERSHELL: &str = r#"  PowerShell:
    (banto list --json | ConvertFrom-Json).sessions |
      Where-Object { $_.activity -eq 'older' -and -not $_.pinned -and -not $_.role } |
      ForEach-Object { $_.id } |
      banto archive -
"#;

const TOP_AFTER: &str = "
For another shell, the keys are on `banto list --help`.
The answer's \"changed\" ids, given to `banto unarchive`, put the list back. Other pages:
  banto list --help        What does a row hold, and which sessions are listed?
  banto archive --help     What does it print, which exit codes, and what does it refuse?
  banto unarchive --help   The same, for putting sessions back.
  banto memory list --help     What does it print, for which project, and which exit codes?
  banto memory search --help   The same, for finding memories by words.
  banto memory sync --help     How are they synced between machines, and what does it send?";

/// The short descriptions the command list shows. Each is one line within the width
/// of the page it appears on.
pub(crate) const LIST_ABOUT: &str =
    "Print the sessions, newest first; --json prints the UI's list as JSON";
pub(crate) const ARCHIVE_ABOUT: &str =
    "Archive sessions, as the list's `d` key does; prints what changed as JSON";
pub(crate) const UNARCHIVE_ABOUT: &str =
    "Put archived sessions back in the list; prints what changed as JSON";
pub(crate) const AGY_ABOUT: &str = "Set up agy for banto's Brigades: install, uninstall, check";
pub(crate) const AGY_INSTALL_ABOUT: &str =
    "Register banto's MCP server with agy and add its plugin; close agy first";
pub(crate) const AGY_UNINSTALL_ABOUT: &str =
    "Remove what install added; agy's own mcp_config.json is left with no servers";
pub(crate) const AGY_CHECK_ABOUT: &str =
    "Say what of that is in place, writing nothing; exits 1 if anything is missing";
pub(crate) const MEMORY_ABOUT: &str =
    "Read or sync a project's shared memory; `import` says how to move older memory in";
/// After the commands of `banto memory`. The one thing about `import` that is for the person:
/// its own page is written to the agent session that reads it.
pub(crate) const MEMORY_AFTER: &str =
    "If an agent session cannot run `banto` in a shell, run `banto memory import` yourself and
paste what it prints into the session.";
pub(crate) const MEMORY_LIST_ABOUT: &str =
    "Print every memory of this directory's project, newest first";
pub(crate) const MEMORY_SEARCH_ABOUT: &str =
    "Print every memory that has all the words, best first, with an excerpt";
pub(crate) const MEMORY_SYNC_ABOUT: &str =
    "Sync this project's memories with a Git repository; shows the changes and asks first";
pub(crate) const YES_FLAG: &str =
    "Carry out the list that had this confirmation code, without asking";
pub(crate) const SETUP_ABOUT: &str =
    "Write config.toml from a few questions; shows the change and asks first";
pub(crate) const VERSIONS_ABOUT: &str =
    "Print the agent version facts Claude Code and Codex keep; changes no list";

pub(crate) const JSON_FLAG: &str =
    "One line of JSON: the list the UI shows, archived sessions included";
pub(crate) const WORDS_ARG: &str =
    "Words a memory must all contain; a word that starts with `-` goes after `--`";
pub(crate) const IDS_ARG: &str =
    "Ids from `banto list --json`, or a single `-` to read them from standard input";

/// Which database a command uses, and how to be sure it is the UI's. The last two
/// sentences are the one place that says what a pane of the UI passes down, since
/// an agent runs these commands there.
const DATABASE: &str = "\
Which database
  The one the running banto uses: the config's `db_path`, else `banto.db` in the data
  directory. The data directory is `--data-dir`, else $BANTO_DATA_DIR, else the config's
  `data_dir`, else banto's default; the config is `--config`, else $BANTO_CONFIG, else the
  default places. \"db_path\" in the output says which database was used: check it.
  The UI passes explicitly selected data and config locations to its panes as absolute
  BANTO_DATA_DIR and BANTO_CONFIG values. Commands resolve their own flags and environment;
  a relative path inside a config is resolved from the command's working directory and may
  select another database. Check \"db_path\" before acting.";

/// What an operator sees of a change made by `archive` or `unarchive`.
const UI_TIMING: &str = "\
When the UI shows it
  A running UI shows the change when it next reloads the list, not at once: when a file under
  an agent's home changes (any session writing one is enough), or when the UI reloads it
  itself. No restart is needed.";

/// Exit 3, the same words on every page that can end in it.
fn refused_line() -> String {
    format!(
        "  {EXIT_REFUSED}  refused: there is no database at that path, or it has another schema than this\n     \
         banto reads. Nothing was read or written. Start the UI's banto once, or run this from it."
    )
}

/// `banto list`, read from the page `banto list --help`.
pub(crate) fn list_see_help() -> &'static str {
    "Run `banto list --help` for the keys of a row, the exit codes and which sessions are listed."
}

/// The whole page of `banto list --help`, after the options.
pub(crate) fn list_page() -> String {
    format!(
        r#"Without --json: one line per session, with its activity, id, title and working directory. It
reads the session files and not banto's database, so it knows no archive marks, pins or
groups, it still shows a brigade's members, and some titles differ from the UI's.

With --json: one line of JSON from banto's database, the list the UI shows with `a` pressed
until archived sessions appear. Take the ids for `banto archive` and `banto unarchive` from it,
and from nowhere else.

A brigade is a team of agent sessions that banto runs: one Director the operator talks to,
and the Workers, Goinkyo and Planner it calls in. A Worker does an errand the Director hands
it, the Goinkyo is an advisor session the Director consults, and the Planner drafts a Plan
for the operator to approve. A session that is, right now, a Worker, Goinkyo or Planner of a
brigade is not listed. A Director is listed, with role "director". The session of a Goinkyo
or Planner that has ended, or of a Worker that was dismissed or whose brigade was disbanded,
is listed as an archived row.
A Codex thread that Codex itself archived (`codex archive`) is not listed here,
and plain `banto list` shows it.

`banto list --json` prints one line:
  "db_path"    the database it read
  "sessions"   the rows, newest first; each row has these keys
    "id"        the session id
    "agent"     "claude", "codex" or "agy"
    "cwd"       the working directory, or null
    "archived"  true if archived in banto (the `d` key of the list)
    "spawned"   true if an agent started the session (a subagent or a teammate), not a person
    "title"     as the list shows it, or null
    "activity"  "busy": a live Claude Code process is working (a turn, or a background command)
                "waiting": a live Claude Code process waits for a person
                "alive": a live process: idle, or any live Codex session, working or not; an agy
                         conversation is "alive" while it is open, and never "busy" or "waiting"
                "today", "week", "older": no live process, by the age of the last write
    "mtime"     the last write, in Unix seconds
    "pinned"    true if pinned
    "group"     the name of its group, or null
    "role"      "director" for a brigade's Director, otherwise null

{DATABASE}

Exit codes
  0  done
  1  any other failure, among them a database that cannot be read
{refused}
  {EXIT_UNREADABLE}  done, but a product's sessions could not be read, so the list is short. Every
     row that was read is printed; a line on standard error says which product and why.
  A refusal prints nothing to standard output and its reason to standard error."#,
        refused = refused_line(),
    )
}

fn verb(direction: Direction) -> &'static str {
    match direction {
        Direction::Archive => "archive",
        Direction::Unarchive => "unarchive",
    }
}

fn opposite(direction: Direction) -> &'static str {
    match direction {
        Direction::Archive => "unarchive",
        Direction::Unarchive => "archive",
    }
}

pub(crate) fn ledger_about(direction: Direction) -> &'static str {
    match direction {
        Direction::Archive => ARCHIVE_ABOUT,
        Direction::Unarchive => UNARCHIVE_ABOUT,
    }
}

/// The last line of `-h` for `archive` and `unarchive`.
pub(crate) fn ledger_see_help(direction: Direction) -> String {
    format!(
        "Run `banto {} --help` for the output, the exit codes and what it refuses.",
        verb(direction)
    )
}

/// The whole page of `banto archive --help` and of `banto unarchive --help`, after
/// the options: one function of the direction, so the two cannot differ.
pub(crate) fn ledger_page(direction: Direction) -> String {
    let (verb, opposite) = (verb(direction), opposite(direction));
    let effect = match direction {
        Direction::Archive => {
            "Archiving hides a session in banto's list and does nothing else: no file under an\n\
             agent's home is touched, and a pane that session has open keeps running."
        }
        Direction::Unarchive => {
            "Unarchiving shows a session in banto's list again and does nothing else: no file under\n\
             an agent's home is touched."
        }
    };
    format!(
        r#"Take the ids from `banto list --json`, never from plain `banto list`. A single `-` instead
of ids reads them from standard input, one per line; CRLF or LF, a leading byte-order mark and
blank lines are fine. `-` cannot be mixed with ids. An id given twice counts once.

{effect}

It prints one line of JSON:
  "db_path"    the database that was written
  "changed"    the ids this call changed, in the order given
  "unchanged"  the ids that already were as asked
That line is an undo record: give its "changed" ids to `banto {opposite}` and the list is as
it was. Calling `banto {verb}` again with the same ids changes nothing and says so.

Every id must be in `banto list --json`, or nothing is written and each id that is not is
named. Any row in it is accepted, including a brigade's Director (the session that leads a
team of agent sessions; its row has role "director") and a live session (activity busy,
waiting or alive), so a script usually leaves those out.

{DATABASE}

{UI_TIMING}

Exit codes
  0  done; also when `-` read no id from standard input: nothing changes and both arrays
     are empty
  1  any other failure, among them a database that cannot be read. With "readonly database"
     in the message, the sandbox the agent runs in does not let it write to banto's data
     directory: `banto list --json` still reads there, and archiving needs the sandbox widened.
  2  wrong usage: no id argument and no `-`, or `-` mixed with ids
{refused}
  {EXIT_UNLISTED}  refused: an id is not in `banto list --json`. Nothing was written. When a
     product's sessions could not be read, the message names it: an id of that product may be
     missing only for that reason.
  A refusal prints nothing to standard output and its reason to standard error."#,
        refused = refused_line(),
    )
}

/// Which project a memory command means and where it reads: the same words on the two
/// pages, since an agent that opened either has to finish from it.
const MEMORY_WHERE: &str = "\
Which project
  The one the working directory is in: the git repository whose working tree holds it (a
  linked worktree belongs to its repository, a submodule to itself), else the directory
  itself. The filesystem root, and the home directory unless it is a git repository, have
  none. Run it from inside the project.

Where it reads
  Only banto's data directory (`memories/` in it): `--data-dir`, else $BANTO_DATA_DIR, else
  the config's `data_dir`, else banto's default. It creates no file or directory there,
  registers no project, opens no database and reads no agent's home. It works with
  `[memory] enabled = false`: turning that off leaves the memories on disk.

What an entry shows
  The time of its last change (UTC), its title, `[local_only]` if it is marked, its
  description and tags, and the path of the file it is kept in. Open that file to read the
  whole memory or to edit it by hand. A control character in a file is shown as `?`.";

/// The empty answers and the exit codes, the same on both pages.
fn memory_ends() -> String {
    format!(
        "\
Answers with nothing to list
  Each is one sentence on standard output and exit 0: the project is not registered (banto
  never saved anything for it), it has no memories, or no memory has all the words.

Exit codes
  0  done, the empty answers above included
  {EXIT_FAILED}  any other failure: a directory with no project (the root, or the home directory), a
     working directory that is gone, a data directory inside an agent's home, a
     `projects.toml` that cannot be read, a lock file that cannot be opened. A memory
     directory banto may not write in fails there, since a lock file is opened for writing;
     the message names the path.
  {EXIT_USAGE}  wrong usage, `memory search` with no word in it
  {EXIT_UNREADABLE}  done, but some files in the project's memory directory are not memories (broken front
     matter, a link, a read error). Everything else is printed; standard error says how many.
  A failure prints nothing to standard output and its reason to standard error."
    )
}

/// `banto memory list` and `banto memory search`, read from the page `--help` names.
pub(crate) fn memory_see_help(command: &str) -> String {
    format!("Run `banto memory {command} --help` for the project, the entries and the exit codes.")
}

/// The whole page of `banto memory list --help`, after the options.
pub(crate) fn memory_list_page() -> String {
    format!(
        "\
Prints every memory of the project, newest first, as text for a person: no limit on how many
and none on how much, unlike the `memory_list` tool an agent has. `banto memory search` finds
memories by words.

{MEMORY_WHERE}

{ends}",
        ends = memory_ends(),
    )
}

/// The whole page of `banto memory search --help`, after the options.
pub(crate) fn memory_search_page() -> String {
    format!(
        "\
Prints every memory that has all of the words, best first, with an excerpt around the first
match. The words are matched, and the hits ordered, as the `memory_search` tool an agent has
does it, with no limit on how many hits and none on how much. A word is found in the title,
the tags, the description or the content, ASCII case ignored; other text, Japanese included,
matches as written. A memory with more of the words in its title or tags comes first, then
in its description, then in its content; among equals, one with the words side by side, then
the newer.

{MEMORY_WHERE}

{ends}",
        ends = memory_ends(),
    )
}

/// The whole page of `banto memory sync --help`, after the options.
pub(crate) fn memory_sync_page() -> String {
    format!(
        "\
Brings the memories of this directory's project in line with its folder in one Git repository,
so that machines that sync with it hold the same ones. Set the repository in config.toml; a
private one, since memories are sent as they are:

  [memory]
  sync_repository = \"<Git URL>\"

It runs `git`, with your credentials and SSH settings, and the commits it sends carry your Git
name and address (`user.name`, `user.email`). It first prints what would be sent,
received and removed on each side, and changes nothing until you agree.

  At a terminal   it asks `[y/N]`; only `y` carries it out.
  Elsewhere       it prints the list and a confirmation code, and ends with status {EXIT_WAITING}.
                  Run `banto memory sync --yes <code>` once the list is agreed to. If the
                  list has changed by then, it prints the new one and its code instead.

An AI agent shows the list to the user and runs the `--yes` command only after they agree.

On a new machine
  1. Let `git` reach the repository, and set your Git name and address.
  2. Set `sync_repository` as above, and `enabled = true` for sessions to use the memories;
     restart banto.
  3. Run `banto memory sync` in each project's directory. Nothing syncs on its own.
  Sync before any `banto memory import` there. Memories are told apart by id, not by text, so
  importing the same notes again leaves two of each.

Which project
  The one the working directory is in, as for `banto memory list`; it is registered if banto
  has not seen it. Its folder in the repository is `remote_namespace` in projects.toml, else
  made from `remote.origin.url` (`github.com/owner/name`). Works with `[memory] enabled = false`.

What is not sent, and what is removed
  A memory marked `local_only`, one that looks like it holds a secret, and a file banto cannot
  read are left alone, and the list says so. Marking one that was already synced removes it
  from the repository at the next sync, and other machines remove it at their next sync; the
  machine that marked it keeps it. The repository's history keeps what is removed.

What it keeps here
  A clone of the repository and, per project, what was last the same on both sides, under
  `memories/sync/` in banto's data directory. A machine without that record cannot tell a
  memory deleted elsewhere from a new one here, and offers to send it back.

After an interrupted sync (killed, Ctrl-C, connection lost), run it again at once on that
machine, before another one deletes or changes the same memories.

Exit codes
  0  done, or there was nothing to do
  {EXIT_FAILED}  a failure: no repository set or it is not banto's, no folder name, `git` or the
     network, no Git name or address to send with, another sync running, or changes left to
     make (run it again)
  {EXIT_USAGE}  wrong usage
  {EXIT_DECLINED}  you answered something other than `y`, or cancelled
     ({cancel}); nothing was sent or changed
  {EXIT_UNREADABLE}  done, but a memory that cannot be read was left alone
  {EXIT_WAITING}  the list was printed and waits for its code; nothing was sent or changed",
        cancel = cancel_keys()
    )
}

/// What cancels a question of `setup` or `memory sync` ([`crate::line_input`]).
fn cancel_keys() -> &'static str {
    if cfg!(windows) {
        "Ctrl+Z on an empty line"
    } else {
        "Ctrl+C, or Ctrl+D on an empty line"
    }
}

/// The whole page of `banto setup --help`, after the options.
pub(crate) fn setup_page() -> String {
    format!(
        "\
Finds Claude Code, Codex, agy and crit, then asks which agent you use, which a Worker is,
whether to use shared memory (and sync it) and whether to review plans with crit. On request it
also asks for the model, effort and agent of the Worker, Goinkyo and Planner. Enter keeps what
is shown in brackets. It starts no agent, `crit`, `git` or network connection.

Which file
  The one banto reads: `--config`, else $BANTO_CONFIG, else the usual place. A named file that
  is not there is made. Before writing, it shows the file or the changes and asks.

A file that is already there
  It keeps your comments and every other key, and writes only what an answer changes. It never
  removes a key, and Enter cannot empty one: to clear a setting, delete its line by hand.

It needs a terminal on standard input and output. A non-empty NO_COLOR turns colour off.

Exit codes
  0  written, or there was nothing to change
  {EXIT_FAILED}  a failure: no terminal, no agent found, a config file that cannot be used or changed, or
     one inside an agent's home. Where banto cannot edit the file, it prints what to set.
  {EXIT_USAGE}  wrong usage
  {EXIT_DECLINED}  you answered n at the end, or cancelled ({cancel});
     nothing was written",
        cancel = cancel_keys()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both OS's text is held to the page's limits on every OS, so the one that is
    /// not this build's cannot drift past them unseen.
    #[test]
    fn each_os_page_fits_its_limits_and_shows_only_its_own_shell() {
        for windows in [false, true] {
            let text = top_for(windows);
            for line in text.lines() {
                assert!(line.is_ascii(), "{windows}: {line:?}");
                assert!(line.chars().count() <= 100, "{windows}: {line}");
            }
            assert!(
                text.lines().count() <= 30,
                "{windows}: leaves room for options"
            );
            assert_eq!(text.contains("jq"), !windows, "{windows}");
            assert_eq!(text.contains("ConvertFrom-Json"), windows, "{windows}");
            assert!(text.contains("banto archive -"), "{windows}");
            assert!(text.contains("another shell"), "{windows}");
        }
    }

    #[test]
    fn this_build_gets_the_shell_of_its_os() {
        assert_eq!(top(), top_for(cfg!(windows)));
    }
}
