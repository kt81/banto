# MCP mediation server

An embedded `claude` session is launched with `claude --mcp-config <file>`
pointing at `banto _mcp --brigade <id> --member <token> --role <role>
[--session <id>]`; Claude Code spawns that as a stdio MCP server and speaks
JSON-RPC 2.0 to it (newline-delimited, no Content-Length framing — requests
carry an `id` and get a response, notifications don't). Because banto controls
the launch argv, the config file lives under banto's own data directory
(`<data dir>/mcp/<brigade_id>-<token>.json`, the data directory being
`dirs::data_local_dir()/banto` unless the operator chose another — below) and is never
installed into Claude Code's own configuration (`crates/banto/src/mcp/mod.rs`
module doc; `crates/banto/src/embedded/emporium.rs`'s `write_mcp_config`).
Every path under the data directory is named in one place,
`crates/banto-io/src/data_dir.rs` (`DataDir`); nothing else joins one.

With `[memory] enabled` on ("Shared memory"), a member's command also carries
`--project-id <id>` and the same server offers the memory tools its role has; a Claude
or Codex session outside any Brigade is then given `banto _mcp --project-id <id>`,
which opens no database and serves the memory tools alone. The rest of this entry is
about Brigade members.

**Child processes find the parent's files.** banto starts other banto processes
— `_mcp` (Claude: the MCP config file; Codex: the `-c mcp_servers.banto.args`
override) and `_hook` (Codex's `SessionStart` hook) — and each of them would otherwise resolve for itself, from
its own environment and from the working directory of the session it serves, which
is not the parent's: a relative `--config`, `BANTO_CONFIG`, `db_path` or home would
name another file (or none), `--config` would never
be heard of, and agreement through inherited variables is not something
Claude or Codex guarantee. So the parent resolves its config file, database and
homes **once** (`crates/banto/src/startup.rs`; a relative input means the
parent's working directory at startup, and is made absolute; an empty path, or
any path when the working directory cannot be read, is left as given — except
that an empty `db_path` is a startup error for every command that opens the store,
naming the key and the config file, rather than a silently non-persistent session;
`_hook` then runs as it does with no store: no briefing, nothing recorded) and
hands the result on. A leading `~` (alone, or before a separator; `\` counts
where it is one) in a path banto reads is the home directory, read once where the
path enters: the config's `db_path`, `data_dir` and
the two `[agent_binaries]` entries, the flags `--config`, `--claude-home`,
`--codex-home`, `--db-path` and `--data-dir`, and the variables `BANTO_CONFIG` and
`BANTO_DATA_DIR`. A shell does not do it for banto: `--data-dir=~/x` reaches it
unexpanded from PowerShell 7, Windows PowerShell 5.1 and Git Bash (measured on
Windows 11, 2026-12-01), and `$env:BANTO_DATA_DIR = "~/x"` is the string as
written. Unread, `~/x` was the directory `~` under the working directory, and a
`data_dir` or home written that way never met the check against the agents'
homes below. `CLAUDE_CONFIG_DIR`, `CODEX_HOME` and `XDG_CONFIG_HOME` are not
expanded (banto has to read what the agent reads), `~user` is not a home, and an
`[agent_binaries]` bare name is still a `PATH` lookup. With no home known the UI
and `_mcp` refuse a `~`, naming where it was written and the way to write a
directory really named `~` (`./~/x`); `_hook` takes that key or variable as unset.
A child is handed absolute paths, so it reads no `~` its parent expanded (and a
handed-over process takes a `~` in its own config as unset rather than stopping).
The data directory is resolved the same way, once, and is
what the default database (`<data dir>/banto.db`) hangs off, so a database named
elsewhere does not move it. Its sources, first hit wins: the `--data-dir`
flag, `BANTO_DATA_DIR` (empty means unset), the top-level `data_dir` key of
`config.toml` (a key under a `[section]` belongs to that section and means
nothing), `dirs::data_local_dir()/banto`. A relative value is made absolute
against the working directory; an empty `data_dir` is a startup error naming the
key and the file; a relative one with no readable working directory is an error
too. A data directory, and equally a `db_path`, inside the resolved Claude home
or Codex home is refused, naming the key and the home (invariant 1): the UI and
`_mcp` fail to start, and the hook, which must never fail the operator's agent,
silently opens no store. "Inside" is judged on where the path leads: its longest
existing ancestor is canonicalised (symlinks and junctions followed, 8.3 short
names and a trailing dot or space resolved on Windows), the rest is read as
written, and names are compared folded on Windows and macOS. Whatever that
cannot see, the filesystem's identity does: a path with an existing ancestor that
is the very directory a home is (same volume and file index, however either was
spelled: `\\localhost\C$\…`, a computer name, a short name) is inside it
(`banto_io::file_identity`). Nothing is created,
and a link made after startup is not seen. Changing the data directory moves
nothing: the new place starts with an empty database. When both a data directory
and a `db_path` are named and the database is not `<data dir>/banto.db`, the
status line says the sweep does not run and that the MCP, request and log files
stay in the data directory (`startup::split_database_notice`). `_mcp` takes it as hidden global flags straight after the
subcommand name: `--parent-config <file>` (the file the parent loaded, loaded the
same way) or `--parent-no-config` (it loaded none), `--db-path`, `--data-dir`,
`--claude-home` and, when it has one, `--codex-home` — each path absolute and a single argument
(spaces and backslashes survive the MCP JSON and the Codex TOML array like the
executable's own path does). A child given them uses
exactly those and does not look at its own environment or working directory for
them — and a child that carries the hand-off but no `--codex-home` has none,
because the parent had none; the same goes for `--data-dir`: a parent with no data
directory passes none, and its child has none rather than finding one of its own
(`consult_goinkyo` then says so, and no message log is written). `--config` is
refused next to the hand-off flags; the two home flags are refused without one of them.

`_hook` cannot: Codex trusts the hook by a hash of its literal command
string, and that string cannot be quoted, so it carries no argument, and the
values travel as environment variables on the member's launch, beside its
identity — `BANTO_PARENT_CONFIG` (or `BANTO_PARENT_NO_CONFIG`) and
`BANTO_PARENT_DB`, and the parent's three agent homes as `BANTO_PARENT_CLAUDE_HOME`,
`BANTO_PARENT_CODEX_HOME` and `BANTO_PARENT_GEMINI_HOME` for each it has (the Codex
hook reads none of them but to refuse a database inside one; the one other file it
reads, a Codex session's rollout, is named by Codex on the hook's own stdin, and is
only read). The homes are there for `_agy_mcp`, agy's MCP server, which is started
by a registration made once and can take no flag: a process handed its answers does
not look for a home of its own, so without them an agy Director could not start a
Codex Worker or read a Codex peer's state. A hook without them (one an
older banto launched) resolves for itself, as does a child started by hand or from
an MCP config written by an older banto. Only banto's own variables are set; `CLAUDE_CONFIG_DIR`, `CODEX_HOME` and the like are never touched —
where an agent keeps its home is not banto's to decide. banto and its panes use the agent's environment variable or its default home. The UI refuses relative agent-home variables, which would resolve differently in each pane. `list` and `versions` do not open panes and accept them. The removed `claude_home` and `codex_home` config keys are refused, with instructions to set `CLAUDE_CONFIG_DIR` or `CODEX_HOME` before starting banto. The home flags are internal and accepted only with the parent hand-off. A member that is already running keeps
the server it was launched with; the next time its pane is opened (re-staging the
brigade, a relaunch, a new member) the MCP config file is rewritten and the
launch argv rebuilt with the hand-off.

**A config file that is there must be usable.** Only a *missing* file is the
defaults (an explicit `--config`/`BANTO_CONFIG` must exist as well). One that cannot
be read (permissions, a directory, bytes that are not UTF-8), is not valid TOML,
gives a known key a value of the wrong TOML type, or gives it a string it does not
take stops banto: the UI, `list` and `versions` print, before any raw mode or
alternate screen, `banto: config file <path> could not be used:` and `toml`'s own
error (line, column, the offending line, what was expected), then `banto did not
start. Fix the file and run banto again.`, and exit 1. There is no escape hatch:
falling back to the defaults would run the operator's agents on settings they did
not choose, with nothing to show their file was never read.

A string the key does not take is the same as a value of the wrong type (decision
2026-11-23: "refuse the typo too"): `worker_agent = "typo"` stops banto at the line
and column `toml` reports, with `` `worker_agent` does not take "typo"; it takes
"inherit", "claude", "codex", "agy" or "select" `` under it. Every setting that reads one
of a fixed set of words is held to it when the file is read: `relay` (`auto` or
`manual`), `worker_agent`, `goinkyo_agent`, `planner_agent`, `goinkyo_consult`, `worker_autocompact`,
`agents`, `default_agent`, each trimmed and case-insensitive, and `[keys] prefix`, which must be exactly
`C-<char>` or one character (`C-b` is read, `c-b` is refused), and with `""` valid only where
it is documented as an escape (`goinkyo_consult`, `worker_autocompact`, `agents`).
Free text that goes to an agent (the model, effort and permission-mode settings,
the prompts) has no fixed set and is not checked: the agent says what it thinks of
it. Unknown keys are the one thing ignored.

A `_mcp` child is held to the same file (`--parent-config`: a missing file is still
the defaults, because a parent names its platform default whether or not one
exists), but it answers through the refusing server (`mcp::run_refusing_server`)
instead of exiting, so the agent that started it reads that the file is broken and
that banto's MCP server must be reconnected (Claude: `/mcp`) or the member
restarted once it is fixed. `_mcp` children started before the break keep working.
`_hook` alone stays lenient (`Strictness::Lenient`: the defaults, exit 0, one JSON
line): it runs inside the operator's own agent and must never fail it over banto's
configuration. A config that breaks after the UI started therefore costs a hook
run every setting in the file, its `[brigade]` templates included, not just the
bad key.

**One banto UI per database.** A banto UI that would open a database another
running banto UI already uses does not start: it exits non-zero with one line on
standard error naming the database, the holder's process id when known, and the way
out (quit that banto, or give this one another database through `--data-dir`,
`BANTO_DATA_DIR`, or the config key `db_path`). The claim
is `single_instance::claim_database`, called in `main`'s UI arm and nowhere else:
`_mcp` and `_hook` are the running UI's own children (the hook is the agent's) and
open the database it holds without migrating it (see "Upgrading banto"), and `list` and
`versions` open none. It comes after the
database path is resolved and checked (a path inside an agent's home is refused
first) and *before* `Store::open`, because opening migrates, and a migration under a
running older banto would leave that one unable to reopen its own database. It also
comes before the terminal is touched, so a refusal leaves the screen alone. The
database's directory is created first so that a first run takes the lock too; the
lock is held until the event loop returns, the five-second shutdown included.

The lock is the operating system's (`std::fs::File::try_lock`: `LockFileEx` on
Windows, `flock` on Unix) on `<database file>.lock` beside the database
(`banto_io::instance_lock`). The path is canonicalised where it can be, so two
spellings of one database (a relative path, a link, `..`, another case of the same
name on a case-insensitive filesystem) meet at one lock file. The lock file is
opened for reading and writing, never deleted, and holds nothing, because Windows
forbids other processes from reading a locked file. The holder's process id is in a
sidecar, `<database file>.lock.pid`, written after the lock is taken and read only
to name the holder in the refusal: a hint, never consulted for the decision, so a
stale or missing one just leaves the process unnamed. *Measured* (worker-8,
2026-11-18, Windows 11 NTFS and WSL2 ext4): the lock is released at once, within
about 24 ms, when its holder exits or is killed hard (20 of 20 cycles); a child
that outlives its holder does not keep it; an append-only handle cannot take a lock
on Windows; and the bytes of a locked file are unreadable to other processes there.
A child that is still being started is different: on Unix it holds a copy of the
descriptor from fork until exec, so closing the file alone would leave the lock
taken for that moment. banto therefore unlocks explicitly when it lets go (measured
on Linux and macOS: about 1 ms at the longest without it, no refusal with it). A
holder killed in that moment does not run that step, and the lock goes when the
child execs.

*When the check cannot be made* because the lock file cannot be opened or locking
itself fails (a filesystem with no locks, as some network shares) the UI starts
anyway and the status line says so with the kind of the I/O error
(`single-instance check failed (…)`): refusing there would keep banto off a share
that merely lacks locks and protect nothing. A directory that cannot be created is
also an unchecked claim, but it does not start the UI: startup stops at the store,
which meets the same directory, exactly as it did before there was a lock. It also
means two bantos on one database, which is what this exists to prevent, can run; the
notice is the only sign. A banto on another database may still run beside this one, in the same data
directory even; the sweep and the file names are discussed under "Working files of
ended members". Not measured: the lock on a network filesystem, and on macOS.

**Upgrading banto.** A newer banto replacing an older one on disk touches three things
that outlive the binary, and each has a rule.

*The database is copied before it is migrated.* When the UI (`Store::open`, in `main`'s
UI arm) opens a database whose `PRAGMA user_version` is above 0 and below the schema
this build carries, it first writes `<database file>.before-v<N>` beside the database
(`banto.db.before-v15`; the file name of a `db_path` elsewhere is kept). `N` is the
version the migration reaches *first*, so the copy always holds schema `N - 1`: a v14
database becomes `banto.db.before-v15` even when this build goes on to v20. That is the
reading of the operator's hand-made `before-v15`, `-v16` and `-v17` beside a v18
database (each is the database before it became that version), and it lets a build
that carries schema `K` name the copy it can go back to, `before-v<K + 1>`, without
knowing which build wrote it. The copy is `VACUUM INTO` (a consistent snapshot) to
`<name>.partial` in the same directory, synced, then given its name by a hard link
(which fails where the name is taken, on NTFS and Unix, where a rename would replace
the file on Windows; a filesystem with no hard links falls back to looking and then
renaming), so a crash leaves at most a `.partial`, which the next start replaces. A
copy that already exists is never overwritten and no other is written: the older one is
the better one, and the start goes on. A copy that appears while this one is being
written is kept too, except on a filesystem with no hard links (FAT, some SMB shares):
there the look-then-rename is not atomic, and a copy that appears between the look and
the rename can be replaced. A brand-new database (no file, an empty one, version 0) and
a current one are not copied. If the copy cannot be written the start fails with one
error naming the intended path and the cause, and the database is untouched, *not
migrated*. A `.partial` is removed by the next start or by the attempt that failed; a finished copy
is never deleted. A database *newer* than the build (`UnsupportedSchemaVersion`) is
refused with the fix in the error: it was upgraded by a newer banto; run that build, or
go back with this build and the newest `banto.db.before-v<N>` beside the database with
`N` at most this build's schema plus one.

*Only the UI migrates.* `Store::open_current` is the door of `_mcp` and `_hook`: it
opens an existing database (never creating one), never migrates, never copies, and uses
it only when `user_version` is exactly the schema this build carries; any other value
(older or newer) is the refusal `banto was replaced on disk; restart banto`, followed by
the two schema numbers. `_hook` stays lenient (a refusal is "no store": no briefing,
nothing recorded, `{}` on stdout, exit 0). `_mcp` completes the MCP handshake, lists its
tools as usual and answers every tool call with that sentence as a tool error, so the
agent can show it rather than only find a server that failed to start. The reason: on
Unix a running banto's executable can be replaced, and the next child the UI starts is
then the new build; if that one migrated, the single-instance lock, which exists so that
nothing migrates a database under a running banto, would be defeated by the UI's own
children.

*The executable is resolved once.* At UI start, before the single-instance claim and the
store (backing up and migrating can take a while, and a banto replaced meanwhile would
otherwise become the baseline on Windows, or resolve to `<path> (deleted)` on Linux),
`exe::BantoExe::resolve` reads
`std::env::current_exe()` and the file's identity (`banto_io::file_identity::file_identity`:
volume and file index through `GetFileInformationByHandle` on Windows, device and inode
on Unix: the probe used for directories, which opens nothing for reading and so works
on a running executable). That value is handed down in `EmporiumSettings::exe` and
`Deps::exe`, and everything that names the executable uses it instead of asking the
system again: the `--mcp-config` file's `command`, the Codex `-c` overrides (the `_mcp`
server and the `_hook` command), the trust pane's argv, and the "can the hook carry this
path" judgment. At each *member open* (a spawn or resume of a brigade member, which will
start `banto _mcp` or the Codex hook) and at the trust pane's open, `BantoExe::check`
reads the identity of that path again: a file that is gone or is another file refuses
the open with the status line `failed to open: banto was replaced on disk; restart
banto`, before any member config is written or anything is spawned. A pane that is not
a brigade member starts no banto child and is not checked. The reason is measured (Linux
under WSL, 2026-11-18): once a binary is replaced by a rename, `/proc/<pid>/exe` reads
`<path> (deleted)`, a path with a space in it, and a `current_exe()` asked at each use
would have handed the Codex hook command a path it cannot carry and dropped the hook
without a sign. A banto that cannot name its own executable at all still starts; each
member open then fails with the system's reason. One that names it but cannot read the
file's identity also starts, and shows one startup notice that a replacement cannot be
noticed this run (with the error kind); its member opens are not refused. Not
measured: what replacing a *running* executable does on Windows (the check covers a
rename-aside, which Windows allows); an in-place rewrite keeps the file's identity and
is not noticed (Unix refuses that while the executable runs).

*`banto --version`* prints `banto <package version> (commit <commit>, schema <n>)`, for
example `banto 0.1.0 (commit abc1234, schema 18)`. The commit is
`option_env!("BANTO_BUILD_COMMIT")`, which `crates/banto/build.rs` sets: a `BANTO_BUILD_COMMIT` already in the
build environment (the release workflow's) wins, cut to 12 characters, otherwise `git
rev-parse` (`unknown` when no `.git` sits beside the workspace or git fails); it is printed as given;
absent or blank it is `commit unknown`. It does not print the dirty flag. The schema is
`banto_io::store::SCHEMA_VERSION`, the number the migrations end at. `-V` prints the same.

**Working files of ended members.** The data directory holds two kinds of
file per member that nothing used to delete: the MCP config
(`mcp/<brigade_id>-<token>.json`, rewritten by the emporium every time it opens
the member) and, for a Goinkyo, the consultation request
(`mcp/goinkyo/<brigade_id>.txt`, written by the `_mcp` process before the member's
row exists); a Planner has the same kind of request file (`mcp/planner/<brigade_id>.txt`)
and its rendered system prompt (`mcp/planner/<brigade_id>.prompt.md`). The **emporium** (banto's own UI process) sweeps them, and only
it — the `_mcp` processes write files but never delete one.
Immediacy is not a goal: a file is removed some time after its member ended.

*What is deleted.* A file, and only a file, for which all of these hold:

1. its name is exactly one banto writes, for a token banto issues:
   `<id>-director.json`, `<id>-goinkyo.json`, `<id>-planner.json` or `<id>-worker-<n>.json`
   in `mcp/` (`<id>` a decimal brigade id from 1 and `<n>` a Worker number from 1,
   neither with a leading zero), `<id>.txt` in `mcp/goinkyo/`, or `<id>.txt` or
   `<id>.prompt.md` in `mcp/planner/`. The one function family
   that writes these names is the parser's only grammar, and a token outside that
   set gets no file at all (a Claude member with such a token fails to spawn;
   a Codex member has no config file and is unaffected). Everything else —
   `7-evil.json`, `07-worker-1.json`, `7-worker-01.json`, `7-Worker-1.json`,
   `7-worker-1.JSON`, the message logs, the database — is never a candidate;
2. `mcp/`, `mcp/goinkyo/` and `mcp/planner/` are real directories: if either is a symbolic link,
   junction or other reparse point it is skipped whole, and a candidate that is
   itself a link or a directory is skipped;
3. the store has no member that owns it: for a config, no member row with that
   brigade and token; for a request, no member row `goinkyo` in that brigade (`planner` for a Planner's
   request or prompt). Only
   the bare `(brigade, token)` of every row is compared, whatever the row's role or
   agent say, and a row that cannot be read at all stops the sweep;
4. the file was last written at least thirty minutes ago, read just before the
   deletion (an unreadable time, or one in the future, is "not old").

*What decides to sweep.* Only a data directory whose own database this process
has open: the resolved database path must equal `<data dir>/banto.db` (compared
as written after both were made absolute; an unknown or relative one, or any
other database — a test profile, a `db_path` in the config — means no sweep).
The store is the whole of the authority, so an instance with another store never
deletes anything, however it shares the directory. This is checked at the edge,
where the emporium runs the command (`Resolved::sweepable_data_dir`).

*When.* Sixty seconds after the emporium's first tick and every ten minutes
after that, and at no other time: ending a member or disbanding a brigade does not
ask for a sweep, since what it just ended is younger than the grace and could not
be deleted. The directories are listed **before** the store is read, then each
candidate's age is read, then it is deleted. A file that cannot be deleted (in
use, no permission, already gone) is counted and tried again next time, never an
error, and a store that cannot be read deletes nothing.

*Why that is enough.* A consultation request exists before its Goinkyo's row, and
a Goinkyo's file names are fixed (`7-goinkyo.json`, `7.txt`) and so reused by the
next consultation: the store alone cannot tell a request about to be adopted, or
a name about to be reused, from a leftover. The age test can, because banto
rewrites a member's config every time it opens the member and writes a request
when it is filed — a file about to be used is minutes old, not half an hour. A
config written while the store is being read is not in the listing at all.

*What this does not guard against.* A wall clock that jumps forward by more than
thirty minutes, or a file restored with an old modification time (either looks
old); a process suspended for more than thirty minutes between writing a request
and registering its Goinkyo; the moment between the last look at a file and its
deletion (there is no "delete only if unchanged"); a data directory whose root is
itself a link, which is taken as the operator's choice; and another banto with a
different database writing the same file names in the same directory (nothing
stops two stores from both using `1-director.json`; only the sweep is safe from
it). It is also assumed, not measured, that a running Claude has read its config
at launch and does not need the file again. The logs and the database are never
deleted.

**Message log (`[brigade] message_log = true`, off by default).** For someone
developing banto who wants to audit what the agents told each other. Every
message `send_to_peer` accepts, and every `consult_goinkyo` request (as the text
the Goinkyo reads), is appended in full to
`<data dir>/logs/brigade-<brigade_id>.log`, written by the
`banto _mcp` process that handled the call (`crates/banto-io/src/brigade_log.rs`).
The messages banto itself writes to the Director about a Plan are logged too, from
banto's own sender (`from=banto`), once the transaction that wrote them has committed
(the store hands the written row back and logs nothing): the `_mcp` process logs a
release, and the UI process logs an approval and the operator's close from the
Planner's tile, since it made those writes and knows the logs directory. The UI process
drops a failed log write without a note, because stderr is the terminal there. A
Director's own `close_planner` writes no message, so there is nothing to log.
The file's name is not configurable, so it is always inside banto's own data
directory (wherever the operator put that). An entry is a header line starting with `@@@` — UTC time, `message
#<queue id>` or `consultation-request`, `from=<token>` and `to=<token>` or
`to=role:<role>` (a display name in quotes after its token), and last
`bytes=<n>` — then the body verbatim, then two newlines:

```
@@@ 2026-11-13T09:15:02Z message #42 from=worker-1 "impl" to=director bytes=34
Parser check finished (synthetic).

```

`bytes=` is the length in bytes of the body as given, nothing the log adds
counted; because the body is verbatim, a line of it can look exactly like a
header, and a reader must skip `bytes=` bytes after the header line (and the two
newlines) rather than scan for `@@@`. Each entry is handed to the OS whole, in one
`write` on an append-only handle; it could interleave with another process's
only if the OS accepted the write short and a second one were needed. No lock is
taken. Measured on one machine (local NTFS, 16 processes at once, entries up to
1 MB each) that never happened — a measurement, not a guarantee. A log that cannot
be written never fails the tool call or changes its result (one note on stderr, never stdout,
the MCP channel; every later entry is still attempted). There is no reader,
rotation or cleanup: **the file holds real conversation content, banto never
rotates or deletes it, and it must not be committed anywhere.** Brigade ids are
never reissued within one database (`brigades.id` is `AUTOINCREMENT`); a replaced
database starts over at 1 and would append to the old files.

**Codex carries the same server a different way — no config file at all.**
Codex has no `--mcp-config` equivalent; the launch instead adds `-c
mcp_servers.banto.command=...` and `-c mcp_servers.banto.args=[...]`
overrides naming the identical `<banto executable> _mcp --brigade <id>
--member <token> --role <role> [--session <id>]` invocation (structured TOML
fields Codex hands its own process spawner directly, not re-split by a
shell), plus `-c mcp_servers.banto.default_tools_approval_mode="approve"` to
bypass Codex's own per-tool approval prompt for this server — repeated on
every single launch rather than written once to `~/.codex/config.toml`, since a
`-c`-registered server can't persist that trust at all, and (measured
2026-07-28) the bypass degrades silently, no error and no warning, the
moment a launch leaves it off (`crates/banto/src/launch.rs`'s
`CodexBrigade::overrides` and the override functions it calls). This is a
different Codex prompt from the hook-trust one gated in "Brigade" below —
tool approval and hook trust are Codex's own two separate mechanisms, solved
two separate ways here.

The server shares banto's own sqlite store with the TUI process and exposes
eight tools. `send_to_peer` and `check_messages`, and no other, carry
`_meta: {"anthropic/alwaysLoad": true}` in `tools/list`, so Claude Code does not defer
them: in the 2026-11-22 demo the Claude Workers never loaded either, called
`check_messages {}` blind, and never read its description. `send_to_peer` is every
member's first real call and the `message` misnaming came from members without its
schema; `check_messages` carries the sentence about an interrupt. Measured on Claude
Code 2.1.330 (Windows, 2026-11-22, from the transcripts): a session created after the
change sent both tools with no `defer_loading` key and called `send_to_peer` with
`text` on its first try, without ToolSearch; four sessions started before it and
resumed by the restart kept sending both with `defer_loading` true (for three of them
the request shape hash was identical before and after). Why: Claude Code records the
conversation's system prompt and the definitions of every tool, descriptions and input
schemas included, in the transcript's `prompt_snapshot` attachment, and `--resume`
sends that recording and not the server's present `tools/list`. Measured on 2.1.334
(Windows, 2026-12-02, a throwaway stdio server, haiku, one run each): a session that
had called a tool whose description said v1, resumed against a server answering v2, quoted
v1, and v2 appeared nowhere in its transcript; the same resume with
`--system-prompt-snapshot off` quoted v2; a fresh session quoted v2. A tool the server
added after the recording was announced to the model but missing from its definitions
and could not be found by ToolSearch, yet a call by its name went through, so a tool
added later is reachable without its description or schema. Whether the recorded
deferral flag is part of what is replayed was not tested directly. So the key takes
effect for a session Claude Code starts with it, and a member created before this build
does not see these two descriptions until it is a new session or is resumed with the
flag, which every resume of a member by this build carries (see "Brigade"). The key
is Claude Code's, and Codex reads the same `tools/list`:
- `send_to_peer(text[, to])` — enqueues a message: a Director broadcasts to
  every Worker by default, or a Worker, Goinkyo or Planner sends to the Director;
  `to` names one specific member instead — the only way a Director reaches
  a Goinkyo or the Planner, since a broadcast never does. Workers and the Goinkyo
  cannot reach the Planner, and a Planner reaches only the Director. A call that sends `message` and no
  `text` is read as if it had sent it as `text`, because that was the one wrong
  name every failing call used whose arguments could be read (47 of 4,132 Claude
  calls and 15 of about 1,030 Codex calls failed on a missing `text`, measured on
  2026-11-22; all 47 Claude failures came from members without the schema in their
  prompt, which was not checked for the Codex ones). A `text` that is absent or
  null counts as not sent; any other `text` wins when both are sent, and an empty
  one is still refused. The schema does not list `message`. A `text` over 25,000 bytes
  of UTF-8 is refused, not cut: the error gives the limit and the size and says to split
  the message or write the long part to a file and send its path. `interrupt_worker`'s
  `text` has the same limit, and it holds for every sender and every recipient, because a
  sender cannot know the recipient's product.
- `check_messages()` — pulls the messages addressed to this session's role
  that it hasn't seen yet, wrapped in framing that names them as relayed from
  another AI rather than a direct operator instruction. A call returns the oldest
  unread messages that fit in 32,000 bytes of UTF-8, counted over the whole result
  (preface and headers included), and moves the cursor only past those. When mail is
  left, the result ends with the line `[banto] N more message(s) waiting. Call
  check_messages again to read them.`, which `tools/measure` keeps out of the last
  message's body. To a Director the preface also says that when banto started the turn
  (its nudge) and not the operator, nobody is waiting for an answer: it writes nothing
  for the operator unless that changes what they must decide, records a change in the
  state of the work with `update_progress`, and ends the turn. The sentence is
  conditional because a Director may read its mail in the middle of a turn the operator
  started, and then the operator is waiting. The nudge's own line is the same for every
  role, so it carries none of this. The cursor is the only page state, so the tool takes no argument.
  Why: Codex 0.172.0 cuts any tool output above about 40,000 bytes of UTF-8, keeping the
  head and the tail and dropping the middle without an error (measured on 2026-11-27;
  ASCII is cut near 40,000 characters, Japanese near 13,000 to 15,000, and no setting
  raises it), and a cursor moved past the cut middle meant the recipient never saw it.
  Over 2026-08-07 to 2026-11-27 the largest message was 24,780 B and the largest delivery
  32,246 B (two messages; the only one past 30 KB, and over the budget, so it would now go
  in two pages). The send limit sits below the budget by more than the framing (766 B at
  most), which makes a page of one message always possible. The page is the most messages
  that fit: all of the unread ones when they fit without the line about the rest, else the
  longest prefix that fits with it. A message too big for a page, which can only have been stored before
  the send limit, is delivered alone, and a page is never empty while mail waits.
  A partly read inbox changes nothing else, because everything that asks whether mail is
  unread compares against the cursor: the relay's unread check, a Claude wake waiter's
  `poll_wake` and `brigade_status` all keep seeing the rest as unread. The wake hook fires
  only for a wake the relay issued, so the remainder wakes no one by itself and nothing
  loops; the relay's idle streak, 60 s cooldown and three attempts per unseen batch are the
  backstop for a member that does not page on its own (a Codex member is woken through
  `codex queue` under the same rules). A batch is what waits past the member's cursor, and
  the relay is told two numbers per member each tick: the cursor and the id of the newest
  waiting message (`RelayObservation::unseen_batch`, one store read that also answers
  whether mail waits). The attempts start over when either differs from the tick before: the
  member read a page, even a partial one, or newer mail arrived. A member that pages
  through a long inbox one wake at a time is therefore woken until it has read all of it,
  and one that reads nothing is woken three times per batch and then left alone until it
  reads or something new arrives. The cooldown and the idle streak are not reset by a
  new batch, so a read does not bring a wake the same minute, and a Codex member's wake in
  flight or held still blocks the next one. A recording made before the batch was observed carries a zero
  batch on every tick and so counts as it did then: the attempts run out over the whole
  inbox. An interrupt behind more than a page of older
  unread mail is not delivered ahead of it, and can be overtaken (see the gate below).
- `add_workers(count, profile?)` — Director only; adds one or more Workers using
  one named profile or the defaults. The operator must request this or have given
  permission in advance. New Workers appear collapsed. Config and Codex hook trust
  are read again for each call; a bad config, unavailable profile or product, or
  `[brigade] max_workers` limit refuses the whole request. Zero allows no additions;
  an over-limit reply names the current count, requested count and limit. Codex also
  requires the product enabled, a resolved home, a launchable banto hook and a trusted
  hook. A profile requires the UI to have started with a config path. The `b` key uses
  the startup settings.
- `remove_workers(members)` — Director only; removes all named Workers or none if
  any name is not a Worker. The operator must request this or have given permission
  in advance. Removing a Worker loses its current turn's work.
- `brigade_status()` — reports this member's identity and a roster of its addressable
  peers, each with its profile name when used, what it is doing right now and whether
  it is holding unread mail from this member. Replaces an earlier bare ping-style health check, added once dogfooding
  showed a Director launched with only the two message tools and no roster information
  mostly never used them. A Claude peer's state is its live file's own word (`busy`,
  `waiting`, `idle`), except that `shell` prints as `idle (background command
  running)`. When several live files name the peer's session — Claude Code leaves
  behind the file of a process that died without removing it — only those whose
  process is alive count (one that records its start time must also match it, so a pid
  since handed to an unrelated process does not keep a dead peer's last word alive),
  `busy` before `waiting` before `shell` before any other, and `not running` means
  every file naming it is dead. Every other reading of the live files follows the
  same rule: the relay's idle reading, the list's activity dots, the quit question
  and the tile's state. Where the platform can read a process's start time
  (Windows, Linux, macOS) that is one start-time check per live file per pass, and a
  file with no recorded start time, or one whose start time cannot be read or parsed,
  counts by its pid alone.
  A Codex peer's state is read from its rollout's last turn marker: `busy (turn in
  progress)` when a turn has begun and not ended (a turn that began more than 2 s before
  the peer's process started, with that start read to the second, was cut off by a
  restart and counts as ended; codex-data-sources-observed-2026-07-26.md, "A turn cut
  off by the process's death"), `idle (turn ended; background work not visible)` when
  the last one ended, `running` when it is alive with no turn record to read, and `not
  running` when it is gone. Its limits: a background command left after a turn is not
  visible, so such a peer reads idle; a pending approval or question is not visible
  either, so such a peer reads busy; Codex never reads `waiting`. The hosted tile can
  disagree, because it reads the pane's own OSC 7501 report first, and that report lives
  in the UI process, which this tool (answered by the separate `_mcp` process) cannot
  see. The relay's nudge reads the same rollout marker, so the nudge and this tool
  agree. A brigade with an open Plan has one more line,
  `Open Plan N "title": state, version V in force` (or `no approved version`), `, a newer
  draft (version D) awaits the operator` when there is one, `, opened X ago.`; beside a
  Planner that is not running it adds that its Plan stays open, that the operator brings it
  back by opening the brigade again, and that the Director is not to call `open_planner`.
  A Director's roster also ends each Worker's, Goinkyo's and Planner's activity with a
  bracket naming its model and effort ("Decision (2026-12-05): a Director is shown
  what its team runs with"); a Worker's, Goinkyo's or Planner's own call shows its
  Director's row without one. A Claude member's is read from the last of its own
  answers in its transcript, `[claude-sonnet-5-5, effort high: last answer 12m ago]`:
  the model is `message.model`, the effort the record's top-level `effort`, and `last
  answer` is the record's age. The newest answer record of its own is the one read, so a
  newer record with no model is not covered by an older one. An answer written before the
  live process started (the live file's `startedAt`) adds `, before this process
  started; a resume may have changed the effort`; with no live process the bracket adds
  `, not running; its next start is a resume, which may change the effort`, and with no
  readable `startedAt` or no readable time it says it could not be compared. A Codex
  member's is its thread's setting, `[gpt-6.1-terra, effort high: thread setting]`. A
  record with a model and no effort says `no effort recorded` in the effort's place,
  which older models' answers and some Codex rows do as a matter of course. Two brackets
  stand for what could not be read: `[model: no turn yet]` (no session id, a projects
  directory that was read and has no transcript for it, or a transcript read to its
  start that holds no answer of the member's own, such as only the first prompt; for
  Codex, a database that was read and has no `threads` row for it) and `[model: not
  found in its record]` (a projects directory that cannot be read, an answer record of
  the member's own with no model that is a string, a search that stopped at its 4 MiB
  cap before the start of the file; for Codex, a database that is missing, will not
  open or fails the query, or a row with no model), kept apart because the second is
  what a change in an agent's file format or place looks like. For a member whose
  product the store does not know, an answer from either product is the answer, and
  one product's failure to read stands only when the other has nothing to add. The words
  are the agent's own, shown through `display_text` and never completed from a
  configured value.
- `consult_goinkyo(kind, title, question, my_case, settled, unsettled, blind_spot[,
  their_case][, about][, alternatives])` — Director-only: files a written
  consultation request and creates the Goinkyo's member row (see "Brigade" above
  for what happens to that row next). `kind` is `arbitration` or `design`; a
  design consultation requires `alternatives`, and `their_case` and `about`
  belong to an arbitration. `title` is required: a short one-line title for the
  consultation, reduced like any text someone else wrote (`display_text`: control
  characters and invisible format characters dropped, whitespace folded) and
  refused when nothing visible is left or when it is wider than 24 display columns
  (a wide character counts two). The operator's list shows it, once the
  consultation has ended, as "Goinkyo: <title>" ("Ending a consultation"); the
  field's description tells the Director not to write the word itself and to put
  what identifies the consultation first, because a row shows only the first 12
  columns of it at the default sidebar width. The Goinkyo's own briefing and request
  file do not carry it. `about` names the Worker the disagreement is
  with, which makes `their_case` required too; omit both for an impasse with
  no specific Worker. Refuses if a Goinkyo already exists for the brigade —
  only one consults at a time; `dismiss_goinkyo` ends the current one. It is
  never refused for the operator's `goinkyo_consult` setting: that is a briefing
  instruction, not a gate (see "How readily a Director consults the Goinkyo").
- `dismiss_goinkyo()` — Director-only: ends the brigade's active
  consultation by removing the Goinkyo's member row (see "Brigade" above for
  what that triggers). Refuses if no Goinkyo is currently part of the
  brigade.
- `name_member(member, name)` — Director-only: sets, changes or clears (empty
  `name`) a Worker's display name (see "Display names" in "Brigade" above for
  the rule). `member` is the Worker's token; the Director, the Goinkyo and the Planner
  cannot be named. The result says what it did or why it refused. The tool's
  description tells a Director when it is worth doing — when it gives a Worker
  a standing role — and that the token stays the address: `send_to_peer`'s `to`
  takes tokens only, and a display name given there is refused with the list of
  token-and-name pairs.
- `request_decision(question?)` — Director-only (by the store's live membership,
  checked again in the write's transaction): records that the brigade is waiting on the
  operator's decision, and returns at once. `question` is optional (at most 4000
  characters, line breaks kept, a longer one refused rather than cut; a `text` a caller
  still sends is ignored and nothing of it is stored); the Director passes the decision
  as `question`, makes the call the last of its turn, and then ends the turn by writing
  the decision in full in its own pane, once, where the operator answers (before
  2026-12-02: write it in the pane first and pass the same text). The description says
  so and says not to write it before calling; the result says to write it now, once,
  and not again in later turns, whether or not a `question` was passed, so it is not
  conditioned on what the Director believes it has already written. The description
  also says that the list and the title show only the fixed tag while the question is
  read on the reading screen; the result says only that the reading screen shows the
  question (or, without one, that it is in the pane). Without `question` the request works as before and the
  screen says the question is in the pane. It does not block, is not named as an ask,
  and its result claims no bell or notification, true whether `request_attention` is on
  or off; a second call while one is open is a new request and replaces the question.
  The question has the request's lifetime: the operator's Enter in the Director's pane
  clears it with the request, and disbanding or deleting the brigade deletes it. Control
  and invisible characters are dropped from it.
  See "Decision (2026-11-15): a Director can tell the operator it is waiting, without
  stopping" and "Decision (2026-11-26): Progress, the decision's question, and the
  reading screen".
- `update_progress(stage, tasks?)` — Director-only, checked as
  `request_decision` is: replaces the brigade's Progress, the state of its work, with
  what it sent, whole or not at all. `stage` (required) is one line naming the phase;
  `tasks` are `{id, state, note?, outside_plan?}` in the order to show them, `state`
  one of `todo`, `doing`, `blocked`, `done`, `dropped`, ids unique. Progress shows the
  latest state and not a history, so a Director sends everything that still matters,
  and calls the tool when state changes, not on every report. `outside_plan` (a
  JSON boolean, not the string `"true"`) marks a task that is not the open Plan's work.
  Absent means false; it is accepted whatever state the Plan is in (none, drafting,
  closed) and has an effect only while a Plan version is in force; banto only reads it and
  never sets or clears it. A key the tool does not list, at the top level or in a task, is
  refused with the keys it takes named, so that a misspelt mark is not ignored and its
  task silently counted against the Plan. The removed `off_plan` is refused with a
  sentence saying where each of its uses went: work running outside the Plan is a task
  with the mark and a state, a decision's reason is at most one line in the Director's
  pane, and work not started and waiting for later is the Director's to keep and tell the
  operator when asked. The description says what a task's note is for (a reader who has
  not seen the conversation; an id never carries the meaning alone; a Plan's task keeps
  the Plan's id) and what the mark is ("Decision (2026-11-30): a task outside the Plan").
  *Limits,* counted in characters and not columns: `stage` 80, a task `id` 16, a task
  `note` 200, at most 40 tasks. A limit exceeded is refused with the field and the limit
  named and nothing is written, not cut. Control and invisible characters are
  dropped and every field is folded to one line, the language kept as written. A stage
  stored over its limit is still read and drawn, cut by width.
  *Stored* as one row per brigade ("Module layout"); a task that is not marked is written
  without the key, so a row with no marked task is as it was before the mark, and a row or
  recording from before it, or one still carrying `off_plan` items, reads as unmarked
  tasks. Every write counts, a write that changes nothing included, because its time says
  when the Director last looked;
  disbanding or deleting the brigade deletes the row, dismissing a Worker does not touch
  it; the write checks in its own transaction that the caller is still the brigade's
  Director. Its result says that the write was recorded and that the operator reads it on the
  reading screen, so nothing about it needs writing in the pane, and says nothing of how
  the turn ends (before 2026-12-02: that the Director may
  end its turn with no text for the operator), because it often stands beside a
  `request_decision` result in one message and the sentence read last before the
  decision is written must not be about stopping. The stage is drawn on the Director's tile and the
  rest on the reading screen (**The Director's stage line.** and **The reading
  screen.** in "The emporium: hosted panes"). See "Decision (2026-11-26): Progress, the
  decision's question, and the reading screen".
- `open_planner(title, request, known?)` — Director-only: opens the brigade's Planner and
  its Plan ("The Planner." in "Brigade"). `title` is checked as a
  consultation's is (reduced, at most 24 display columns, refused when nothing visible is
  left); `request` is the operator's words verbatim and `known`, optional, what the Director
  already knows, each at most 20,000 characters and refused rather than cut, `known` with
  nothing visible counting as absent. It is refused, with the reason, when the caller is not
  the Director, when a Planner or an open Plan exists (the answer says to call
  `close_planner`), and when the Planner's product is refused; that last answer names the
  `[brigade] planner_agent` setting that decided the product and the ways out, and the other
  product is never used instead. The request file (`mcp/planner/<brigade>.txt`) is written first:
  the title, "What the operator asked for, in their words (verbatim):" and the request,
  and, when `known` was given, "What the Director already knows (the Director's words, not
  the operator's):" and it. A failed write refuses and leaves no row. The result tells the
  Director to tell the operator in one line that a Planner is drafting a Plan with them, not
  to instruct the Planner while it plans, and that banto sends a message when the operator
  approves a version. The description adds that the request goes to the Planner whole: not
  in parts to Workers first, and not cut into parts by the Director either (its view of how
  to divide it goes in `known`, as a view), that work already under way which the request
  covers is named in `known` (its Progress id, what it is, what is left), that other work
  in flight is finished first or kept in Progress in words, and that `send_to_peer(to: "planner")` is for
  an answer to a check the Planner asked for, an amendment or a review finding, several
  together, never status, because each message wakes it over its whole context.
- `read_plan(part?, pending?)` — every member: the brigade's open Plan, or "This brigade has no open
  Plan." It gives the request in the operator's words and the version in force, saying
  whether the operator approved it or the Planner released it, and the state. Without `pending`, only the
  Planner and the Goinkyo are given a pending draft's body (the Goinkyo reviews a first
  draft before the operator approves it, and is told that it is not approved and that a newer
  one may replace it); anyone else is told that a newer draft awaits the
  operator's approval, or, before any approval, that the Plan is drafting with nothing
  settled, so that no Worker builds from a draft and the Director's context does not carry
  two bodies. Whether a version is approved is what this tool says; a message that says so
  only tells the reader to look. A view too long for one result comes in parts, cut at the
  same 32,000-byte budget as a `check_messages` page for the same reason (Codex cuts the
  middle out of a tool output over about 40,000 bytes, silently): at line boundaries, a line
  longer than a part at a character boundary, and a view that fits is one part with no
  header. Every part of a longer view begins `[banto] Plan N, version in force V, part i of
  n`, with `, draft D` after the version for the Planner and the Goinkyo when there is a pending draft, and
  every part but the last ends `[banto] More of this Plan follows: call read_plan with part =
  i+1.` `part` is a whole number from 1 (without it, part 1); a number past the last is an
  error that says how many parts there are, and anything that is not a whole number of 1 or
  more is an argument error. The versions are in the header because the Plan can change
  between two calls and nothing holds a reader's place: the description tells a reader whose
  header shows another version than the previous part's to start again from part 1. There
  is no argument for a version. The line for a version that is not a release says how it was
  approved: by the operator (the key), by the operator in crit, or by the Director,
  reporting the operator's words, with the words in quotation marks. `pending: true` is the
  Director's alone (anyone else is refused, saying so) and gives the newest draft whole
  through the same parts, headed "Not approved: do not start work on it or pass it to
  Workers.", with one line on how it can be approved and the draft's version in each part's
  header; the body is never cut. With no draft waiting it says so. Without `pending` the
  Director is given what it always was: no draft.
- `approve_plan(number, version, words)` — Director-only: puts the newest draft in force as
  the operator's approval, on the Director's report of the operator's words. All three are
  required. `number` and `version` are what the Director read; a newer draft answers "Stale"
  and names it, a version already in force or a Plan with no such draft answers that
  nothing was approved, and a Plan that is not open answers that no such Plan is open.
  `words` is folded to one line, refused when empty and refused with the limit (500
  characters) when longer, never cut. banto checks only that the caller is this brigade's
  Director and the three facts above; it does not check that the operator wrote the words
  ("Decision (2026-12-17): a Plan is approved by the key, in crit, or on the operator's words", item 3). The description says what counts as the operator's words (their text
  in the Director's pane, Remote Control included, and their answer to `request_decision`) and
  what does not (another member saying they agreed, a yes given before the version existed).
  The approval and the message to the Director are written in one transaction, as the key's
  are, and the export is written as after the key. The reply tells the Director to say in one
  line which version was approved with which words, that banto's message is read with
  `check_messages`, and not to reread the draft.
- `write_plan(body, summary)` — Planner-only: records a new draft version and never replaces
  what is in force. The limits are those of "The Plan." in "Brigade"
  and a limit exceeded is refused with nothing written. The result says the version
  is a draft that the operator approves with a key on the reading screen, and that the
  Planner may end its turn with no more text for the operator. The Plan's first draft also
  writes a message from banto to the Director in the same transaction, when `goinkyo_consult`
  is `design` or `decisions` and the brigade has a Director (*The first-draft message* in
  "Brigade"); the message is logged after the commit as a release's is, and the result then
  adds that the Director was told and that findings reach the Planner through it. A later
  draft writes no message.
- `release_plan()` — Planner-only: puts the Planner's newest draft in force without the
  operator's key and tells the Director in the same transaction, for a Plan the operator has
  already approved a version of. The description says what it is for: a change that leaves
  the operator's things alone, and a change to one of them only when the operator already
  said it, with their words at the head of the summary, said where (the pane named by whose
  it is), and only the change they named; otherwise the draft stays a draft and the Planner
  asks the Director to put the question with `request_decision`. Adopting work already under
  way takes their words like any change to the scope, and the key is needed only for a first
  approval, when the operator said they will read a change first, and when they rebuilt the
  Plan with the Planner. See "Decision (2026-12-16): after approval, what the operator
  decides and what the Director carries out". Refused when no version was ever approved and
  when the newest version is not a draft.
- `close_planner(result)` — Director-only: closes the Plan with `completed` or `abandoned`,
  removes the Planner's row, archives its session and writes the export, the first three
  in one transaction and the export after it, whose failure is said in the answer and never
  undoes the close. `completed` is refused, with "Nothing was changed.", on the conditions of
  "The Plan." in "Brigade"; the description says them to the Director, and the refusal for an
  open task adds that a task of the Plan which is only waiting is not marked `outside_plan` to
  close. The answer reads
  "Plan N closed as X. The Planner is gone and its session archived." and then where the
  export went or why it could not be written. Of these five tools `read_plan` is open to
  every member; the other four check the caller's role from the store at call time and
  again inside the write's transaction.

- `interrupt_worker(member, text)` — Director-only (by the store's live membership,
  checked again in the write's transaction): delivers `text` to a Worker as an
  ordinary message and, for a Claude Worker whose relay is on, has banto refuse that
  Worker's next tool calls (up to 3) until it reads it. It cannot stop a turn: see
  "Interrupting a Worker's turn" under "Auto-relay". Both arguments are required;
  `member` is one Worker token of the caller's own brigade (no broadcast; the
  Goinkyo and the Director are refused). A wrong type is an error and an unknown key
  is refused, because the server otherwise reads arguments by name and ignores keys it
  does not know, so a misspelt argument would pass without a word. The one
  exception is `message`, read for `text` by the same rule and for the same
  reason as in `send_to_peer`, and an error about it names `text`. The result says
  what banto decided, waiting up to about 2 s for it, or that the request is queued
  and `brigade_status` shows what followed, or that the member is gone. The tool's
  description says what it does not do (below). See "Interrupting a Worker's turn" under
  "Auto-relay".
- `interrupt_gate(tool_name, agent_id)` — not for a model: the answer to the
  `PreToolUse` hook of a Claude Worker whose relay is on, from the Worker's own
  `_mcp` (below). It is listed in `tools/list`, since the hook can only call a tool
  the server lists, and a Codex briefing does not name it.

What the other tools show of a name, looked up live on every call and never
cached in the server process (so a rename is visible to the very next call):
`brigade_status` adds, per peer, the name in quotes after the token and the
peer's agent product when the store knows it (`worker-3 "impl" (Claude) — idle`;
a Director's call adds the model bracket after the activity, as written under
`brigade_status()` above),
and the caller's own name to its `You are …` line; `check_messages` headers and
`send_to_peer`'s `Delivered to …` add the name in quotes after the token
(`[from worker-3 "impl" — to you]`).

The text of a message is pulled, never stdin-injected: even though the embedded
banto is the sole writer to a child's stdin, injecting a peer's message there would
forge operator input mid-turn; a tool result respects turn boundaries and carries
the firewall framing for free (`crates/banto/src/mcp/mod.rs` module doc). The fixed wake instruction under "Auto-relay" starts a turn, so a message can
cost its recipient a turn. It writes
nothing into a *busy* member's pane: `interrupt_worker` refuses the Worker's tool
calls from a hook instead, and the message itself still travels by pull.

**Verified end to end against real Claude Code** (`docs/notes/mcp-spike.md`,
2026-07-23, follow-up 2026-07-25): `claude --strict-mcp-config --mcp-config
<file> --allowedTools "mcp__banto__banto_ping" -p "..."` round-tripped a real
handshake, tool list, and tool call against `banto _mcp` launched exactly as
production code launches it. The spike's own stated gaps, not glossed over:
multiple concurrent `_mcp` servers under real sqlite contention, and
non-Windows, were both explicitly marked "not yet verified" there. The
2026-07-25 follow-up is what motivated the role-briefing mechanism above and
the ping-to-`brigade_status` rename: a full day of dogfooding produced zero
Director-initiated messages, traced to a member having no idea a brigade
existed in its own context at all — an information gap, not a reliability one.

