# Data sources (measured 2026-07-19, Claude Code 2.1.215)

| Source | Content |
|---|---|
| `~/.claude/projects/<encoded-cwd>/<uuid>.jsonl` | Session body. One JSON per line |
| First few records of the jsonl | `{"type":"custom-title","customTitle":...}` / `{"type":"ai-title","aiTitle":...}`. The priority is `custom-title`, then `ai-title`, then the first user message (which is all an older format, or a session Claude has not titled yet, has). banto reads a 256 KiB head and, for a larger file, a 64 KiB tail that looks only for a later `custom-title` (a `/rename`). The `ai-title` is no longer always in the head. Measured 2026-11-20 on 62 real transcripts that had one: the 14 from Claude Code 2.1.202 through 2.1.209 had it within the first 32153 bytes; the one from 2.1.227 had it at byte 421969; of the 47 from 2.1.318 on, 13 had it inside 256 KiB (the earliest at byte 455), the median was at byte 283781 and the latest at byte 1057871. Nothing was measured between 2.1.227 and 2.1.318. Its value never changed within a file, and Claude repeats the record, but a 64 KiB tail would have held one at only about two thirds of the positions a growing file passes, so the tail is not used for it. Instead, when the file is larger than the head and neither a usable `custom-title` nor a usable `ai-title` (one that is not blank, the same test the title itself applies) was found in the head or the tail, banto looks, one line at a time, at the lines that start within 2 MiB after the head's last whole line (the read stops at 2 MiB + 64 KiB + 1 bytes so that the last of them can be read whole), and copies and parses only a line that begins `{"type":"ai-title"` and is at most 64 KiB without its newline. Of a longer line the first 64 KiB + 1 bytes are read and the rest is passed over, and it is not parsed; a line that cannot be parsed, or a last line with no newline yet, is skipped, and a line that is not valid UTF-8 cannot be parsed, so such an `ai-title` is missed. Only a line's beginning is tested, so text quoting such a record inside another record's string cannot match: a raw newline never occurs inside a JSON string. The line ends are found by std's `read_until`/`skip_until`, not by a search of banto's own and not by the `memchr` crate. Cost, 31 real transcripts where the scan runs, scan call alone: release 8.03 ms against 8.06 ms with `memchr`, debug 10.4 against 11.4 ms; 2 MiB of synthetic lines with no hit: 0.37 against 0.99 ms release, 0.50 against 1.22 ms debug. A search written over a buffer with `windows()` or `iter().position()` was 5 to 30 times slower in debug. A larger head (512 KiB, 1 MiB) was rejected: +52% and +198% total parse time, and it still missed the 1057871 case. A file with no `ai-title` yet shows its first user message until Claude writes one. A read error during the search makes the answer unremembered, like the tail's. A `custom-title` also sets `SessionMeta.title_is_custom`, so that banto's own title for a consultation's session (see "Ending a consultation") never replaces the operator's `/rename` |
| First record of the jsonl | `{"type":"agent-setting",...}` marks a session run by a spawned agent (subagent / Agent-Teams teammate); interactive sessions open with a `mode` record instead. Sets `SessionMeta.is_agent`, persisted in the store (schema v2) |
| `~/.claude/sessions/<pid>.json` | Live state of a running session: `pid`, `sessionId`, `cwd`, `status` (`busy`, `waiting`, `idle`; and, measured on Claude Code 2.1.323, 2026-11-13, `shell` — the turn has ended but a background shell command of the session, or of one of its sub-agents, is still running; when that work ends Claude is re-invoked, reads `busy` again and then `idle`), and `waitingFor` beside `waiting` (measured the same day on 2.1.323: `"input needed"` while the session sat in the picker of a question the model had asked, `"dialog open"` while the OPERATOR had a slash-command picker such as `/model` open that the operator had opened, after which `status` went back to `idle`; **not measured:** the value for a permission prompt, for a dialog the product opens on its own, and what `status` says when a dialog is opened over a running turn; a table of reason strings — `permission prompt`, `sandbox request`, `worker request`, `goal proposal`, `input needed`, `dialog open` — was only read in the Claude Code bundle; banto reads the field leniently, a value that is not a string is ignored and keeps the record, and only the exact string `dialog open` means anything), `kind` ("interactive"/"bg"), `name`, `updatedAt` — observed present on both Windows and Linux/WSL. `procStart` is the process's own kernel-reported start time: Linux/WSL records `/proc/<pid>/stat`'s raw `starttime` ticks, while Windows records the raw creation FILETIME (each matched directly against a live process on this machine, 2026-11-10). macOS records the text of `LC_ALL=C TZ=UTC ps -o lstart= -p <pid>`, for example `Mon Nov 30 03:43:04 2026` (measured on Claude Code 2.1.332, 2026-11-30: all three live sessions equalled that output, and the process JST read as 12:43:04, so it is UTC); it is whole seconds, so the comparison is exact to the second at best, and banto reads it as Unix seconds against the kernel's `pbi_start_tvsec` from `proc_pidinfo`. How `ps` pads a day below 10 was not observed (no process on that Mac started on such a day; libc's `%c`, measured with `date`, pads with a space), so the parser takes any run of blanks. `RawLiveSession` carries it as optional, so an absent or unrecognized value falls back to bare pid liveness; when it is comparable, banto rejects a recycled PID that belongs to a different process. A start time that cannot be read or parsed, or that reads as 0, declines to the pid and is never a mismatch. (Observed directly on this machine's installed Claude Code version; not claimed for every version or platform.) |
| `~/.claude/history.jsonl` and others | Unused in the MVP |

**Timing (measured 2026-07-25, Claude Code 2.1.219).** The session-body and
live-state files do not appear together: `sessions/<pid>.json` is written at
**startup**, while the session's `<uuid>.jsonl` is only created at its
**first recorded activity** — a turn, a slash command, a `/rename`. An
untouched session therefore has an id and no history file at all,
indefinitely (observed: a Worker sitting at its prompt for minutes with no
jsonl anywhere).

That is why id discovery for a freshly-spawned session (emporium brigade
Workers) matches `sessions/<pid>.json` by the pid banto itself spawned, and
falls back to scanning session files only when the direct child isn't
`claude` itself. Waiting on the jsonl alone deadlocks: an unidentified Worker
is invisible to the relay engine, so it can never be nudged into the first
turn that would create the very file discovery is waiting for.

**A hosted Claude pane follows its process to another session id.** `/clear`, `/branch`
and an in-pane `/resume` move a running `claude` to a different session id while its pid
stays, and its live file starts naming the new id (auto-compaction does not: 2.1.318 and
later compact in place, same file and id). Each tick banto reads, once for the whole tick,
the roster and the live files, and for every hosted Claude pane whose own process
(its pid, or the nearest `claude` below it) reports an id other than its key: a brigade
member is renamed and its row moved (`MemberSessionForked`, the name the event keeps in
the record/replay format and the pane log); any other pane is renamed with no store write
(`PaneSessionMoved`). Without it the pane would read unknown (no live file names its key),
the quit confirmation would count it, and its next resume would open the conversation it
left. A move onto an id **another pane already holds** (an in-pane `/resume` of a session
open elsewhere) changes nothing, the store included, since renaming would put two panes
on one key and writing it would resume the conversation twice (invariant 4); the status
line says so once per pane and id. "Already holds" covers a pane being opened and another
member's row whose pane is closed (`SetMemberSession` moves a session id between rows); it
covers a member whose own pane is gone too, since that write would take the id as well. The
refusal is not final: the move is sent again every few ticks while the process still reports
the new id, so the pane is renamed once what held the conversation lets go (the open fails,
the other pane closes, the other row changes). A move is believed only after the same one has
held for two consecutive ticks (a live file missing or torn for one tick while a nested
`claude -p` runs must not rename the pane onto the nested session and back), and only from a
live file whose process is alive, a dead file naming the pane's own key included. A tick that
could not read every brigade's members names no move at all, member or solo: the missing
brigade could be where the pane belongs or the row that holds the id. A Codex pane has no
live file, so none of this reads it; a Codex *member* is followed another way, next.

**A hosted Codex member follows its pane to another thread, from what its hook recorded.**
Codex switches thread inside one process, same pid, with `/new`, `/clear`, `/fork` and an
in-pane `/resume` (measured on Codex 0.169.0, whose log database attributes the new thread
to that pid). The SessionStart hook then fires once, at the next typed turn, with the new
thread's `session_id`, and `banto _hook` records it in the member row's
`briefed_session_id` and `briefed_at`. When that id is not the row's `session_id` and was
recorded at or after the moment the pane's process was spawned (the column is never cleared,
so an older value is a previous process's) the gather proposes the same `MemberSessionForked`
as for Claude, through the same watch: believed after two ticks, sent again while the core
refuses it, held ids refused as above (another member's row, a pane, an open in flight),
nothing changed and the store unwritten. The hook's word alone is not proof, so two more
things must be confirmed first: the newest row of the new thread in `logs_2.sqlite` names the
pane's own child pid, with the start-time check that guards against a recycled pid
(`codex_liveness::is_thread_owned_by`), and the new thread is a listed Codex session. The
listing is the only guard against a sub-agent thread of the same process: such a thread may
run the hook and its log rows would name the same pid, but neither has been observed (a
read-only count on the development machine found eight recorded hook rows, none naming a
sub-agent thread, while most of its threads were sub-agent threads). The guard rests on the
provider recognising the sub-agent `source` shape, so a Codex release that changed that
shape would let a pane be re-pointed onto a sub-agent's thread: the wrong identity, though
never a double open. An unconfirmed change moves nothing and is told once per stretch, after
thirty ticks, because neither the log row nor the reload that lists the new rollout has been
timed against the hook and a notice about a thread that is confirmed seconds later would read
as a verdict (`<member> of "<brigade>": Codex switched to session <id>, which banto cannot yet
tie to this pane (it is not a listed Codex session | Codex's log does not show this pane's
process writing it); not following it`); once it is confirmed the pane moves with no word.
The count is kept across a tick that could not read the roster, so such a tick neither
restarts it nor lets the notice be said twice. A move already admitted is not checked against the log
again while the core refuses it. Which command switched the thread (`source`) is neither
stored nor read; it is not needed to follow the pane.

Consequences, none repaired by banto:
- A brigade is named by its Director's current session title, so after a Director's `/new` it
  is named by the new thread's title.
- The old thread reads as running while the process lives, since its newest log row still
  names that pid, so banto refuses to open it in another pane. That fails safe.
- `/new` in a git working directory can put the new thread in a worktree, and staging takes
  the Director row's cwd for fresh Workers and the Goinkyo, so those start in the new
  thread's directory.
- Between the command and the next typed turn nothing says the pane moved: the hook has not
  fired. That gap is benign, since a nudge that arrives in it becomes the new thread's first
  turn, which fires the hook.
- **Not covered:** a solo Codex pane. No hook runs in it and it has no row to record the
  change in, so it keeps the key of the thread it was opened on.

Note: the format is undocumented and subject to change. Defend with **lenient
parsing** (ignore unknown records/fields, skip broken lines) plus tests against
synthetic fixtures. **Never bring real session data into the repository.**

