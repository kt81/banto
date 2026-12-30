# Codex data sources (observed 2026-07-26, this machine's installed Codex CLI)

Nothing like Claude Code's layout: no `projects/`, no per-session `.jsonl`
directory tree banto walks itself. Discovery reads a sqlite table and a name
index; the behavior below is from banto's implementation unless marked observed.

| Source | Content |
|---|---|
| `$CODEX_HOME` (else `~/.codex`)`/state_5.sqlite`, `threads` table | One row per session. Columns banto reads: `id`, `title`, `cwd`, `rollout_path`, `first_user_message`, `updated_at_ms`, `archived`, `source`, and, when present, `history_mode` and `name`. The filename (`state_5.sqlite`) is what this machine's installed version uses; a future Codex CLI could rename it |
| `$CODEX_HOME/session_index.jsonl` | Legacy names used by discovery: for each id, the last valid physical record with a nonblank `thread_name`, trimmed; `updated_at` does not choose the winner. Malformed, invalid UTF-8 and over-1 MiB lines are skipped; a valid final line need not end in a newline. The limit includes the newline when present. Synthetic tests cover these choices; the ordering agrees with the batch reader in Codex source tag `rust-v0.169.0`, not an observation of the installed binary |
| `threads.rollout_path` | The session transcript file itself, under a `sessions/` tree whose internal (date-partitioned) layout banto does not rely on — the path comes from the column directly, never from walking the tree |
| `threads.cwd` | Carries a Windows extended-length path prefix (`\\?\`) that a rollout file's own recorded cwd does not — normalized once, in `provider::codex`, at the point this becomes `SessionMeta.cwd`. It is also the *resolved* path in the on-disk letter case (measured, Codex 0.169.0), so tying a freshly started pane to its thread compares the row's raw `cwd` column (the normalization above is for `SessionMeta.cwd` only; the comparison writes the verbatim prefixes plainly itself) with the **spellings of the spawn directory** (`file_identity::DirectorySpellings`: the typed spelling and its `canonicalize`d form, verbatim `\\?\` and `\\?\UNC\` written plainly, letter case ignored only on a volume probed to fold it), never with `==` and never by opening the reported path: the spellings are measured once, on the directory banto has just spawned in, and a reported path (a transcript cwd, a registry key) is only text, because opening one on a dead share blocked the UI for 21 s (measured). The Claude live file and transcript head are matched the same way — Claude records a symlink's target in the case typed — and so is the directory-trust key check. Not covered by spellings: a path only partly resolved, a bind mount or a hard-linked directory, a short (`PROGRA~1`) name; none has been seen reported |
| `threads.updated_at_ms` | Milliseconds since the Unix epoch, application-reported by Codex — not a filesystem mtime the way Claude Code's is. `SessionMeta.mtime` says so |
| `threads.source` | Who started the thread. Measured (Codex 0.147 and 0.166–0.167.1): an ordinary session is plain text — `cli`, or `exec` for `codex exec` — while Codex's own automatic-review sub-thread of a session (title `Guardian review`, model `codex-auto-review`, one appearing beside every launch or resume) is a JSON object in the same TEXT column, `{"subagent":{"other":"guardian"}}`. `provider::codex` **does not list** a row whose `source` parses as a JSON object with a `subagent` key — in both `discover` and `find_new_sessions`, so no list, no Worker discovery and no liveness decoration can take one for a session. Everything else stays listed: plain text of any value (including ones never seen), empty, an object without that key, unparsable text, a non-text value, text that is not valid UTF-8, and a schema with no `source` column at all — only a positively recognised sub-agent is hidden, since hiding a real session costs more than showing a stray thread. Decided by `source`, never by `threads.thread_source` (newer, nullable, its value for the same thread changed between those versions) and never by title. Anything banto keys by such a thread's id (pins, groups, archive marks) simply no longer matches a listed row |
| `$CODEX_HOME/logs_2.sqlite`, `logs` table | Process liveness (the Codex-side double-resume guard, `codex_liveness::is_thread_alive`), fresh solo Codex attribution during discovery, and the check that a Codex member's new thread is its pane's own (`codex_liveness::is_thread_owned_by`, under "A hosted Codex member follows its pane"). Real schema, read from a real, live `~/.codex/logs_2.sqlite` on this machine (2026-07-27): `id, ts, ts_nanos, level, target, thread_id, process_uuid, ...`, with `CREATE INDEX idx_logs_thread_id_ts ON logs(thread_id, ts DESC, ts_nanos DESC, id DESC)` — the newest row per `thread_id` is exactly what that index is for |
| `logs.process_uuid` | `pid:<PID>:<suffix>`. Confirmed against that same real database: the newest row's pid for the session actually running matched a real, live process (cross-checked via `Win32_Process`); three finished sessions' newest rows named three dead pids |
| `logs.ts` | Unix **seconds** (confirmed by comparing a real row's value against the current clock — not milliseconds, unlike `threads.updated_at_ms`). Compared against `sysinfo::Process::start_time()` (also unix seconds, and available on every platform `sysinfo` supports — unlike Claude's Linux/WSL-only `/proc` ticks comparison) for the pid-recycling guard: a process that started strictly after this log row was written cannot be the one that wrote it. A start time that cannot be read (`sysinfo` reports 0 for a process of another account that it found but could not open) counts as no live process, so the thread reads as not alive |

**Shared daemon liveness limit (observed 2026-12-02, codex-cli 0.173.0).**
A thread using the managed app-server daemon has the daemon's PID in its tagged
log rows, so banto reads it as alive while that daemon lives, even after the
thread closes, and refuses to resume it. The tagged rows also name only the
daemon while the thread is open, so a daemon PID cannot simply mean the thread
is dead. When the daemon shut down the observed thread, its newest row was the
DEBUG message `session_loop{thread_id=<id>}: Agent loop exited`; banto does not
read that message. Codex panes banto starts use an in-process app-server and do
not have this daemon ambiguity.

Measured again on 2026-12-30 with codex-cli 0.180.0, on Windows only, logged out,
in throwaway homes with a stand-in model. A count is the number of homes.

- A thread made or resumed by plain `codex` (no `-c`) stayed refused after its
  TUI closed: at once and about 2 minutes later (3), and about 9.5 minutes later
  (1); longer was not measured. A thread first made in a banto pane and then
  resumed by plain `codex resume` did the same (2).
- Just under a minute after the TUI closed, the daemon wrote the `Agent loop
  exited` row for the thread while staying up. banto still refused.
- Waiting and opening another conversation on the same daemon did not end the
  refusal.
- `codex app-server daemon stop` ended it (4), as did `codex remote-control stop`
  with remote control never enabled (2), which stops the daemon.
  `daemon stop` left the daemon's `pid-update-loop` process running.
- `codex app-server daemon restart` ended it for a thread that had written that
  row (3). A thread closed shortly before (4) or still open in a TUI (1) got
  rows under the new daemon's PID and stayed refused.
- Once that row was written, `codex resume <id>` with a `-c` override outside
  banto opened the thread in-process, and after it closed banto allowed a resume
  (2). About 40 seconds after the close, before the row, Codex refused it itself:
  `This conversation is open in another app` (2).
- With the daemon stopped under an open TUI, the TUI stayed at `Reconnecting to
  server…` for over a minute and banto read the thread as closed and allowed a
  resume (once by each stop command). What follows if the daemon returns was not
  measured.
- Log rows are written late, by the daemon and by an in-process TUI alike: none
  about 5 seconds after a turn, present after 20. Until then a new thread reads as
  closed, and one pane closed that early left no row (1). That Codex batches the
  writes is inferred.

**Reading a database Codex itself may be writing (measured directly against
both `state_5.sqlite` and, independently, `logs_2.sqlite` — including a read
against the real, live `logs_2.sqlite` on this machine while it was warm —
rather than assuming one database's answer transferred to the other;
rusqlite 0.40.1 bundled; the workspace has since moved to 0.43.0 and these were
not measured again).** Two open forms,
both able to read correctly, neither always safe alone:
- `mode=ro` is always correct — it sees every committed row, including a
  writer's in-flight commits. By a comparison of names, sizes and mtimes it wrote
  nothing; a later comparison by content hash (macOS, 2026-12-10, a scratch
  database and agy's residue) found that it rewrites the `-shm`'s contents on the
  first read. Opening it against a **cold** database (no `-wal`/`-shm` sidecars
  yet) also creates those sidecars on first touch: a write into a directory banto
  promises never to write to.
- `immutable=1` never creates a sidecar, but read against an **actively
  written** database it can silently return a stale or incomplete snapshot —
  wrong, not just old.

The resolution: stat for the `-wal` sidecar first. Present -> `mode=ro`
(warm, correct, no new sidecar since one already exists). Absent ->
`immutable=1` (cold, correct, no sidecar created). This is correct in every
case and zero-write in every case but two: the `-shm` contents a `mode=ro` open
rewrites (not seen by the name/size/mtime comparison), and **crash residue** — `-wal`
present, its `-shm` sidecar absent (e.g. Codex was killed mid-write) — where
`mode=ro` recreates a fresh `-shm` on that first read, a single ~32KB write.
It is SQLite's own coordination index, not banto's data, and Codex's own
next run would create it regardless, but it is a write, so the README's
read-only section names it rather than smoothing it over.

One more edge, benign: a **TOCTOU** gap between the stat and the open — a
database that was cold a moment ago gets a writer between the two, and this
approach opens it `immutable=1` anyway, returning the pre-write snapshot
rather than an error. Stale for one poll cycle, not wrong, and
self-correcting the next time discovery stats and finds `-wal` now present.

Note: like Claude Code's format, this is undocumented and can change between
Codex CLI versions. Same defense: **lenient parsing** (a malformed row is
skipped, not fatal) plus synthetic-fixture tests. **Never bring a real
`~/.codex` database into the repository.**

Each discovery reads the whole name index and keeps the last usable name for
each distinct id in memory. The per-line bound limits a single allocation,
not total scan time or the number of names retained; both grow with the index.
For a legacy row (including a missing or unrecognized `history_mode`), a
nonblank `threads.title` distinct from the trimmed first user message wins;
otherwise an indexed name wins, followed by the original database title. For
`paginated`, banto uses the trimmed nonblank `threads.name`, then the trimmed
nonblank first user message, and the session has no title if neither exists (the
list then shows `(no title)`, never the id; a sentence that must say which session
it means uses the first eight characters of the id); it does not
use an older title or index name. The first-message fallback is banto's display
choice. An unreadable or absent index leaves the other fallbacks in use, and a
read error partway through leaves the names already read in use. The mode-based
name selection is guided by the list reader in Codex source tag `rust-v0.169.0`
and exercised with synthetic databases; the full cause of any observed missing
session remains unverified.

**Live-reload watch:** `crate::watch` watches `CodexHome::rollout_dir`
(`<codex_home>/sessions/`, recursively) so a new session's rollout file
appearing triggers the same debounced reload a Claude Code change does. It also
watches an existing Codex home non-recursively for create, modify and remove
events naming exactly `session_index.jsonl`, including creation and replacement.
Unrelated paths, including sqlite and log files, do not trigger reloads through
this home watch, and no access event triggers one under any watched root (see the
`notify` watch note below). A home missing at startup is not watched later;
failure to register the optional home watch leaves the other watches running.
Synthetic watcher tests cover index creation and replacement; they do not prove
what events an installed Codex emits for a rename. Measured against a synthetic
WAL-mode database shaped like `state_5.sqlite`: a write never touches the
main file's own mtime (everything lands in its `-wal`/`-shm` sidecars), and a
running session writes somewhere in `$CODEX_HOME` on every turn —
`logs_2.sqlite` on every log line — so an unfiltered directory watch would
fire far more often than the rollout tree's one event per turn, across
database writes that do not require a session-list reload.

**Busy/idle detection** (the relay engine's Codex-side signal —
`crate::codex_activity`; Claude Code publishes its own `status: busy` in
`sessions/<pid>.json`, which Codex has no equivalent of): no source above
records "is this session mid-turn right now" directly, and two timing-based
readings of `logs_2.sqlite`/the rollout file were tried and measured unsound
before landing on a third. Rollout mtime stayed pinned at its first-write
timestamp for an entire generation (file size grew 18KB -> 75KB across about
a minute of active writing; the reported mtime never moved). A
`logs_2.sqlite`-write-staleness threshold (120 seconds idle) was checked
against three real sessions' own `task_started`/`task_complete` markers as
ground truth and found wrong outright: the largest genuinely-within-a-turn
gap measured was 135 seconds, the smallest genuinely-between-turns gap was 1
second — those two distributions overlap completely, so no fixed threshold
can separate them. What is sound: tailing the rollout `.jsonl` itself for its
own `task_started`/`task_complete` event markers, a state read rather than a
clock — paired 1:1 with no exceptions across all 9 turns observed. The tail
window grows (`tail_turn_marker`/`TAIL_MAX_BYTES`) rather than staying fixed,
since a `task_complete` record was observed re-embedding the turn's full
final message on one line north of 11KB — a small fixed tail can land
entirely inside that one line and misreport idle right when the answer
matters most.

**What the markers mean, and where the signal stops.** The same tail is what the
emporium's "is it idle?" question asks of a hosted Codex session (see "The emporium:
hosted panes" below). A started turn is `task_started` (alias `turn_started`); a
turn that ended is `task_complete` (alias `turn_complete`) or `turn_aborted` (an
interrupt, a replaced turn, an ended review, a budget stop); the last such record in
the tail decides (a start after an abort is mid-turn again; what follows a
`replaced` abort is not among the facts below, so nothing is assumed about it), and
no marker at all is "unknown", never "idle". The relay's Codex-side reading is the
same function, so an interrupted Codex member now counts as idle for nudging too;
before, it read as mid-turn until its next turn. *Read in the Codex source at tag
`rust-v0.168.0` (not measured here):* all three are written to the rollout in both
of Codex's history modes; an errored turn ends in a `task_complete` that carries an
`error`; the requests that block a turn on the operator (approvals, questions,
elicitations) are never written to it. **Known limit of the rollout:** Codex records
nothing about a command it left running after the turn ended. *Read in the same
source:* a background terminal survives the end of the turn and is stopped only by
`/stop` or at session shutdown, its exit is not durable in the legacy history mode,
and nothing re-invokes the model when it ends. *Measured 2026-11-13 on this machine's
installed Codex (`codex-cli 0.168.0`):* a command left running stayed alive for 108 s
after `task_complete`, with no rollout or sqlite change and no re-invocation at its
end. Read from the rollout alone, such a session reads as idle.

**A turn cut off by the process's death.** A Codex process that dies inside a turn
leaves a `task_started` with no end, and Codex's resume writes none either. Counted
2026-12-01 on this machine: 2 turns cut off out of 1347, on `codex-cli 0.171.0` and
`0.172.0`. Read from the marker alone, a member on such a thread would read as busy
until its next turn once a process runs on it again: the relay would never wake it,
`brigade_status` would say `busy (turn in progress)`, and its unread mail would hold the
brigade-quiet bell (mail the relay is still going to deliver does not count as the
brigade waiting on the operator). So a `task_started` dated before the process that now
owns the thread started reads as ended. The time it is compared with is the pane's spawn
time for the relay and for a Codex pane outside any brigade, and the owning process's
start time for `brigade_status`, which has that to the second only: it reads a start as
cut when it is more than 2 s before the owner's start read to the second. An end marker
is read as it always was. A start with no readable timestamp, or with no owner time to
compare with, stays mid-turn: the one wrong answer to avoid is idle for a turn that is
running.

*Premise:* the turn is run by the pane's own Codex process. banto always gives Codex
a non-boolean `-c` override, which makes it run its own in-process app-server
instead of attaching to the shared daemon (measured 2026-11-23,
`docs/notes/codex-wake-spike-2026-11-23.md`). The same override keeps Codex's
remote control (`/rc`) out of reach, because Codex offers it only for conversations
its background server runs (`docs/notes/codex-remote-control-2026-12-30.md`). A pane
attached to a shared daemon could have a turn that began before its TUI and is still
running, and this rule would read it as idle. Not measured: a thread moved onto a
pane with `/resume` while another process still runs its turn.

*Measured 2026-12-01 on `codex-cli 0.172.0`, Windows:* a throwaway thread had its
terminal hung up mid-turn and was resumed with banto's argument shape. The resume
wrote nothing to the rollout. The resumed TUI reported OSC 7501 `working` about 2.1 s
after launch and `idle` about 2.4 s after, while the rollout still read mid-turn; a
`codex queue` sent 12 s after the resume started a new turn about 8 s later, with
no typing (`docs/notes/codex-cut-turn-resume-2026-12-01.md`).

**The pane's own report (OSC 7501).** The Codex TUI announces its lifecycle state in
its terminal output, and banto reads that announcement. The format is the Program
Status Protocol, a published protocol and not Codex's own: `ESC ] 7501 ;
state=<idle|working|blocked|done|error>:app=codex[:kind=<permission|question|auth>]
ST` (ST is `ESC \` or BEL; spec
<https://www.superlogical.com/rex/docs/build/program-status>, proposed by Mitchell
Hashimoto in <https://mitchellh.com/writing/program-status-osc7501>; it also has
`id=` sub-records, `progress`, `title`, `msg` and a `?` feature query). How it is
read: the pane's `vt100` parser hands every OSC it does not implement to
`Callbacks::unhandled_osc` once the sequence is complete, whichever chunks it
arrived in; `banto_core::program_state::parse_osc` reads the one it cares about (at
most 4096 bytes; an unknown state, a missing `state=` or the `?` form is not a
report, except for the cut-short case below; unknown keys are ignored). The terminal
bytes the parser sees are untouched, and the report arrives inside
`Event::PtyOutput`, an event that already exists, so it is recorded and replayed
with everything else. Only the **root record** is kept; a report naming a sub-record
(`id=`) is parsed and dropped, and the `?` query is **not answered**. `clear`
removes the pane's report, which sends it back to the rollout rule. It is held per
process (a new process starts with none) and read only for a pane known to be Codex
*now*: the product is read from the current session list row and from the relay's
current facts about its member, each time it is asked, and never kept. If the two
both speak and disagree the pane is not known to be any product, and neither is a
pane they both leave silent; for such a pane the rollout decides, as for one that
never reported, and nothing is laid over the list (what the pane said is kept and
counts again if it becomes known to be Codex). A pane of another product is never
read this way. Why: a remembered "is Codex" could be up to a tick
stale after a list reload and let an old report decide. Two parser details. The
terminal parser keeps the sequence number and fifteen more `;`-separated parameters,
so text after the fifteenth `;` of a payload never arrives (a conforming report has
no `;` outside `id` and unknown keys; Codex writes `state` first). A payload that
fills every parameter the parser keeps, in which no usable `state=` arrived and that
is not a `?` query, is taken as possibly cut short and ends the pane's reported
state as `state=clear` does (the rollout rule decides until the next report), unless
`id=` arrived (then it was about a sub-record and the root is untouched). Why: a
report that may have been cut could be the one that ended a working or blocked
state, so the reader closes to the previous rule when unsure rather than keep
believing the old state. A sequence cut short by CAN after a complete state still
counts, by the parser's own behaviour. Cost: processing output does the list-overlay
work only when that pane's reported state changed in that chunk.

What the report is worth. *Read in the Codex source at tag `rust-v0.168.0`
(`tui/src/terminal_program_status.rs`, `chatwidget/status_surfaces.rs`,
`chatwidget/turn_runtime.rs`, `app.rs`):* it is written when the TUI's lifecycle
state changes (only then) and no setting turns it off; `state=clear` goes out when
the TUI exits or is suspended. `blocked` is an approval, question or verification
prompt on screen (kind permission, question or auth). `working` is a turn running or
pending, **background terminals of the session still running**, a goal active after
a turn, and also its MCP servers starting — which is the `working` then `idle` a
pane shows at start-up. `done` and `error` follow a completed or failed turn and
revert to `idle` only when the operator interacts with the pane (a key, a non-empty
paste, a non-motion mouse event; focus reports, resize and mouse motion do not), so
a pane can sit in `done` for good, and nothing in the stream tells who produced the
input: a host's own writes acknowledge it the same way. An interrupt goes straight
to `idle`. A resumed thread starts `idle` (replayed history never produces `done`).
*Measured 2026-11-13 on this machine (`codex-cli 0.168.0`):* the sequences arrive in
`PtyOutput` chunks, so ConPTY passes them through, and over six turns the `working`,
`done` and `idle` transitions led or matched the rollout-based sample by at most
about a second.

*Measured 2026-12-02 on Windows with `codex-cli 0.173.0`, one run through
ConPTY:* a new session reported `working` then `idle` at startup and `working`
after a prompt. An approval screen produced a standalone BEL immediately
followed in the same output chunk by
`ESC ] 7501 ; state=blocked:app=codex:kind=permission ST`; refusing it produced `working` then
`idle`, and exit produced `state=clear`. Each OSC ended with ST (`ESC \`). The
launch used `-a on-request`, `approvals_reviewer="user"`, and banto's three
notification settings: `tui.notifications` set to `approval-requested`,
`async-question`, and `plan-mode-prompt`, `tui.notification_method="bel"`, and
`tui.notification_condition="always"`. With the account's default
`approvals_reviewer=auto_review`, a harmless command was automatically approved
and no approval screen appeared. By code inspection, banto's parser reads the
observed report as `Blocked(Permission)`; the UI's mark and sound were not
exercised in this measurement. **Not yet observed on a real session:** other
`blocked` kinds, including `question` and `auth`, and `working` for work left
running after a turn.

**Limits of the report.** It describes the thread the TUI *displays*: a TUI showing
another thread than the member's would mislead, and nothing in the stream says
which. Sub-records are dropped, so sub-agent activity is still not tracked (a Codex
parent's turn ends without waiting for its children). The `?` query is not answered;
that is the one thing that would make Claude Code report over the same protocol
(from the 2.1.323 bundle, read and not run).

**Directory trust** (`crate::directory_trust`, advisory-only, read-only): banto
reads Claude Code's own record of whether it has been told to trust a directory
(the agent's `.claude.json` — `~/.claude.json`, or inside `$CLAUDE_CONFIG_DIR` when that is
set, read from banto's own environment — its
`.projects[<path>].hasTrustDialogAccepted`, keyed by whatever
exact string a past launch happened to pass as cwd, no normalization — the same
real directory was found stored under both backslash and forward-slash forms
disagreeing with each other). It **gates nothing**: no keystroke is typed or held
on its word. It exists to explain a silence: a Claude Worker parked on that prompt
starts nothing, is discovered by nothing, and would otherwise sit there saying
nothing at all, so the emporium's discovery poll says so once in the status line. It
fires only on a recorded refusal, not on the absence of a record, because Claude
writes an explicit `false` when an operator declines — treating "never seen this
directory" as a refusal would have meant a warning on every directory opened for the
first time.

It used to be the gate on the first line banto typed into a Codex Worker (Codex's
own `config.toml` record) and into a Goinkyo (this one), and it was the wrong
witness for both: Claude never records trust for the home directory, Codex was seen
to write no trust key outside a git repository (so an already-trusted pane waited
for ever), and a stale `true` typed the line into a screen that was not a prompt.
That first line is now a command-line argument, which waits for nothing, so
no registry gates it — see "Brigade" below.

