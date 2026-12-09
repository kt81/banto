# The session list from a script: `list --json`, `archive`, `unarchive`

Three commands read and change the session list without the UI, for a script or for
an agent that has never seen banto. Their manual is the help: `banto --help` for the
workflow in one example, and `banto list --help`, `banto archive --help` and
`banto unarchive --help` for the JSON shapes, the exit codes and what each refuses; a
test collects every key the commands print from the real structs and fails when the
page does not name it. This file says what the
commands promise and where they stop. Why they are commands and not an MCP server or
a skill: "Decision (2026-12-02): the session list is reached by commands".

The modules: `banto_core::listing` (the row's shape and the refusal texts),
`banto_core::archiving` (reading the ids, deciding which are unlisted, the outcome),
and in the `banto` crate `list_json.rs`, `archive_cli.rs`, `ledger_cli.rs` (opening
the database and reading the list) and `help.rs`.

## `banto list --json`

One line on standard output: an object with two keys.

- `db_path`: the database it read.
- `sessions`: the rows, newest first (by the last write; the session id breaks a tie).

A row has these eleven keys, always all of them:

| Key | Value |
|---|---|
| `id` | the session id |
| `agent` | `"claude"`, `"codex"` or `"agy"` |
| `cwd` | the working directory, or `null` |
| `archived` | `true` if archived in banto (the list's `d` key) |
| `spawned` | `true` if an agent started the session (a subagent, a teammate), not a person |
| `title` | the title as the list shows it, or `null` |
| `activity` | `"busy"`, `"waiting"` or `"alive"` for a live process; `"today"`, `"week"` or `"older"` for none, by the age of the last write ("Activity indicator"). An agy conversation is `"alive"` while its presence lock reads as open and is never `"busy"` or `"waiting"` here |
| `mtime` | the last write, in Unix seconds |
| `pinned` | `true` if pinned |
| `group` | the name of its group, or `null` |
| `role` | `"director"` for a brigade's Director, otherwise `null` |

*Which rows.* The list the UI shows with `a` pressed until archived sessions appear:
agent-run sessions, archived sessions and Directors are all in it, each marked by its
key. Not in it:

- a session that is, right now, a brigade's Worker, Goinkyo or Planner (it belongs to
  its brigade; the session of a Worker or Goinkyo that was dismissed, or of a Planner
  whose Plan closed, is an archived row, and so is any Worker's, Goinkyo's or
  Planner's when its brigade is disbanded; a Director's is an ordinary row);
- a Codex thread that Codex itself archived (`codex archive`): banto only reads that
  flag and never writes it, so it has no archive mark of banto's to set or clear;
- a session of a product the `agents` setting leaves out.

*Titles.* The title is the list's, so the session of an ended Goinkyo is "Goinkyo:
<title>" and that of an ended Planner "Planner: <title>". Plain `banto list` does not
do this: it reads the session files and no database, so it has no archive marks, no
pins or groups, shows brigade members, and titles those sessions as the provider does.
Ids for `archive` and `unarchive` come from `list --json`.

The read is one consistent read of the database. A database that cannot be read is an
error (exit 1), never an empty list.

*A product that cannot be read.* The rows come from the agents' own files as well as
from the database, and one product's may be unreadable (today only agy's index, "agy
data sources", "When the index cannot be read"). The call then answers with the
rows of the others in full, prints one line to standard error for each product that
could not be read, naming it and the reason, and ends with exit 5. Plain `banto list`
does the same. An answer that ended 5 is not the whole list: a program that needs every
product treats it as short. Claude and Codex are held to this rule too: before it, a
failure of either failed the whole read (an error for `banto list`).

## `banto archive` and `banto unarchive`

The ids are given as arguments, or as a single `-` that reads them from standard
input: one per line, CRLF or LF, blank lines skipped, a leading byte-order mark
ignored. `-` mixed with ids is a usage error. An id given twice counts once.

Every id must be in `list --json`. If any is not, nothing is written and the message
(on standard error, exit 4) names each id that is not, and names any product whose
sessions could not be read in this call, since an id of that product is then missing
only for that reason. A Director's row and a live
row are listed, so they are accepted; scripts usually leave them out.

The call changes all of its ids in one transaction or none. It prints one line:

- `db_path`: the database that was written.
- `changed`: the ids this call changed, in the order given.
- `unchanged`: the ids that already were as asked.

That line is an undo record: `changed` given to the opposite command puts the list
back as it was, and an id that was archived before the call is not in `changed`, so it
stays archived. Calling the same command again changes nothing and says so (`changed`
is empty). A `-` that reads no id from standard input is a successful call with both arrays
empty; no id argument and no `-` is a usage error.

Archiving hides a session in banto's list and does nothing else: no file under an
agent's home is touched, and a pane that session has open keeps running.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | done; also when `-` read no id from standard input (nothing changes, both arrays empty) |
| 1 | any other failure, among them a database path inside an agent's home and a database that cannot be read |
| 2 | wrong usage: no id argument and no `-`, or `-` mixed with ids |
| 3 | refused: no database at that path, or a database whose schema is not the one this banto reads |
| 4 | refused (`archive`, `unarchive`): an id is not in `list --json`; nothing was written |
| 5 | `list`, `list --json`: done, but a product's sessions could not be read, so the answer is short; every row that was read is on standard output and the reason for each product is on standard error |

A refusal prints nothing on standard output (exit 5 is not one: it prints the answer); its reason, with what to do, goes to
standard error. `list --json` and the two commands refuse a missing or foreign
database in the same words.

## How the database is opened

The commands open the existing database and use it only if it is at exactly the schema
this build knows. They never create it, never migrate it and never take the UI's
single-instance lock, so they run beside a running UI (a write waits for a lock the UI
holds, as the UI's own writes do). A missing file is exit 3: start the UI's banto
once. The same holds for a database a newer banto migrated, and for one an older banto
left behind.

Where the database is follows the UI's resolution ("Configuration" in the README): the
config file (`--config`, `$BANTO_CONFIG`, then the default places), then the data
directory (`--data-dir`, `$BANTO_DATA_DIR`, `data_dir`, the default), or `db_path`. A
data directory or `db_path` inside an agent's home is refused as it is for the UI.

The only thing these commands write is the archive marks.

## Known limits

- **They can write to a different database from the UI's.** The UI passes explicit
  data and config locations to its panes as absolute environment variables. A command
  still resolves its own flags and environment, so overrides can select another database;
  check `db_path` in the output.
- **Relative paths inside a config depend on the working directory.** A relative
  `data_dir` or `db_path` is resolved against the resolving process's cwd, so a pane
  can reach a different database from the UI even when both read the same config.
- **The UI shows a change at its next reload of the list, not at once.** A reload is
  caused by a change under an agent's home or by an action the UI itself takes; a write
  to banto's database alone is not watched. How long that takes with no agent active
  is not measured. A restart always shows it; no restart is needed otherwise.
- **The names are banto's first promise to a program.** The command names, the key
  names, the values of `activity` and `role` and the exit codes are what scripts will
  depend on. No earlier part of banto offers a machine-facing contract, so there is no
  precedent for how a change to one would be announced. A change is a dated decision
  here.
- **A sandboxed agent can read and not write.** Observed 2026-12-02 from a Codex session
  (codex-cli 0.173.0) on a synthetic database in a folder of its own under `%LOCALAPPDATA%`. The
  session's permissions, read from the instructions it was given and not inferred from
  a config file, were `sandbox_mode=workspace-write` and `approvals_reviewer=auto_review`,
  which allow writes only to the workspace and the system temporary directory. There
  `list --json` exited 0 and read the list; `archive` and `unarchive` each exited 1
  with nothing on standard output and `could not write <path>` on standard error, the
  cause being SQLite's `attempt to write a readonly database` (error code 8). Nothing
  was written (checked by reading the database again from outside the sandbox), no
  approval was asked for and no permission was raised. Inferred, not tried: the real
  data directory is the same kind of place, outside the writable roots, so a Codex
  session with those settings would read the real list and fail to change it. An
  operator who wants such a session to archive has to widen what its sandbox may
  write, or run the command outside it; how to do that is Codex's setting, which this
  file does not describe. The help page says what the failure means. Not observed for
  Claude Code.
- **Not measured:** what the UI shows for a live session or a Director that a command
  archived, and a read of a database while the UI is writing a large transaction.
